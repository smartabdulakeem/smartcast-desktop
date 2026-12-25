use std::sync::Mutex;

#[derive(Debug, Default)]
struct ClockInner {
    started: bool,
    paused: bool,
    start_us: i64,
    pause_started_us: i64,
    total_paused_us: i64,
    last_emitted_pts_us: Option<i64>,
}

/// Thread-safe monotonic presentation timestamp (PTS) calculator that removes
/// paused intervals so pause/resume produces a single gap-free MP4 timeline.
///
/// Exact 1:1 port of Android's `PauseOffsetClock.kt`: emits zero-based timestamps
/// (`raw_now_us - start_us - total_paused_us`), returns `None` before `start` or
/// while paused, and clamps out-of-order inputs strictly forward.
#[derive(Debug, Default)]
pub struct PauseOffsetClock {
    inner: Mutex<ClockInner>,
}

impl PauseOffsetClock {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(ClockInner::default()),
        }
    }

    pub fn start(&self, now_us: i64) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.started = true;
            guard.paused = false;
            guard.start_us = now_us;
            guard.pause_started_us = 0;
            guard.total_paused_us = 0;
            guard.last_emitted_pts_us = None;
        }
    }

    pub fn pause(&self, now_us: i64) {
        if let Ok(mut guard) = self.inner.lock() {
            if !guard.started || guard.paused {
                return;
            }
            guard.paused = true;
            guard.pause_started_us = now_us;
        }
    }

    pub fn resume(&self, now_us: i64) {
        if let Ok(mut guard) = self.inner.lock() {
            if !guard.started || !guard.paused {
                return;
            }
            let paused_delta = (now_us - guard.pause_started_us).max(0);
            guard.total_paused_us = guard.total_paused_us.saturating_add(paused_delta);
            guard.paused = false;
            guard.pause_started_us = 0;
        }
    }

    pub fn is_paused(&self) -> bool {
        self.inner.lock().map(|g| g.paused).unwrap_or(false)
    }

    pub fn adjusted_pts_us(&self, raw_now_us: i64) -> Option<i64> {
        let mut guard = self.inner.lock().ok()?;
        if !guard.started || guard.paused {
            return None;
        }
        let candidate = raw_now_us
            .saturating_sub(guard.start_us)
            .saturating_sub(guard.total_paused_us)
            .max(0);
        let monotonic = match guard.last_emitted_pts_us {
            Some(prev) if candidate <= prev => prev.saturating_add(1),
            _ => candidate,
        };
        guard.last_emitted_pts_us = Some(monotonic);
        Some(monotonic)
    }

    pub fn elapsed_active_us(&self, now_us: i64) -> i64 {
        let Ok(guard) = self.inner.lock() else {
            return 0;
        };
        if !guard.started {
            return 0;
        }
        let effective_now = if guard.paused {
            guard.pause_started_us
        } else {
            now_us
        };
        effective_now
            .saturating_sub(guard.start_us)
            .saturating_sub(guard.total_paused_us)
            .max(0)
    }

    pub fn elapsed_active_ms(&self, now_us: i64) -> u64 {
        (self.elapsed_active_us(now_us) / 1_000) as u64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_pause_offset_clock_excises_multiple_pauses() {
        let clock = PauseOffsetClock::new();
        assert_eq!(clock.adjusted_pts_us(1_000_000), None);
        assert_eq!(clock.elapsed_active_ms(1_000_000), 0);

        // Start at t = 10s
        let t0 = 10_000_000i64;
        clock.start(t0);
        assert!(!clock.is_paused());
        assert_eq!(clock.adjusted_pts_us(t0), Some(0));
        assert_eq!(clock.adjusted_pts_us(t0 + 500_000), Some(500_000));
        assert_eq!(clock.elapsed_active_ms(t0 + 500_000), 500);

        // Pause for 2.0 seconds: [11s, 13s]
        clock.pause(t0 + 1_000_000);
        assert!(clock.is_paused());
        assert_eq!(clock.adjusted_pts_us(t0 + 1_500_000), None);
        assert_eq!(clock.elapsed_active_ms(t0 + 2_500_000), 1_000);

        // Resume at t = 13s
        clock.resume(t0 + 3_000_000);
        assert!(!clock.is_paused());
        assert_eq!(clock.adjusted_pts_us(t0 + 3_033_333), Some(1_033_333));
        assert_eq!(clock.elapsed_active_ms(t0 + 4_000_000), 2_000);

        // Pause again for 3.5 seconds: [14s, 17.5s]
        clock.pause(t0 + 4_000_000);
        assert!(clock.is_paused());
        assert_eq!(clock.adjusted_pts_us(t0 + 5_000_000), None);
        assert_eq!(clock.elapsed_active_ms(t0 + 6_000_000), 2_000);

        // Resume at t = 17.5s
        clock.resume(t0 + 7_500_000);
        assert!(!clock.is_paused());
        // Active time at 18.0s = 8.0s - (2.0s + 3.5s) = 2.5s
        assert_eq!(clock.adjusted_pts_us(t0 + 8_000_000), Some(2_500_000));
        assert_eq!(clock.elapsed_active_ms(t0 + 8_000_000), 2_500);

        // Out-of-order timestamp is clamped strictly forward
        assert_eq!(clock.adjusted_pts_us(t0 + 7_900_000), Some(2_500_001));
    }
}
