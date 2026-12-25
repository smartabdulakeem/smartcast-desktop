use crate::storage::settings::AudioMode;
use std::collections::VecDeque;
use std::sync::Mutex;

const MAX_QUEUED_SFX: usize = 16;

#[derive(Debug)]
struct QueuedSfx {
    samples: Vec<i16>,
    gain: f32,
    offset: usize,
}

/// Thread-safe saturating Int16 PCM mixer for Mic + Internal Loopback + queued procedural SFX.
/// Accumulates in `i32` and clamps to `i16::MIN..=i16::MAX` so loud signals never wrap around.
#[derive(Debug, Default)]
pub struct PcmAudioMixer {
    sfx_queue: Mutex<VecDeque<QueuedSfx>>,
}

impl PcmAudioMixer {
    pub fn new() -> Self {
        Self {
            sfx_queue: Mutex::new(VecDeque::new()),
        }
    }

    pub fn enqueue_sfx(&self, samples: Vec<i16>, gain: f32) {
        if samples.is_empty() {
            return;
        }
        let safe_gain = if gain.is_finite() {
            gain.clamp(0.0, 2.0)
        } else {
            0.0
        };
        if safe_gain <= 0.0 {
            return;
        }
        if let Ok(mut queue) = self.sfx_queue.lock() {
            while queue.len() >= MAX_QUEUED_SFX {
                queue.pop_front();
            }
            queue.push_back(QueuedSfx {
                samples,
                gain: safe_gain,
                offset: 0,
            });
        }
    }

    pub fn clear_sfx(&self) {
        if let Ok(mut queue) = self.sfx_queue.lock() {
            queue.clear();
        }
    }

    /// Drains up to `frame_count` mono samples from all queued SFX clips, applying each clip's
    /// gain and saturating cleanly to `i16`. Always advances offsets even if `collect == false`
    /// so stale sounds do not pile up when SFX mixing is muted.
    pub fn drain_sfx_mono(&self, frame_count: usize, collect: bool) -> Vec<i16> {
        if frame_count == 0 {
            return Vec::new();
        }
        let Ok(mut queue) = self.sfx_queue.lock() else {
            return vec![0i16; frame_count];
        };
        if queue.is_empty() {
            return vec![0i16; frame_count];
        }

        let mut accum = if collect {
            vec![0i32; frame_count]
        } else {
            Vec::new()
        };

        let mut i = 0;
        while i < queue.len() {
            let entry = &mut queue[i];
            let remaining = entry.samples.len().saturating_sub(entry.offset);
            let count = frame_count.min(remaining);
            if collect {
                let start = entry.offset;
                let gain = entry.gain;
                for idx in 0..count {
                    let scaled = (entry.samples[start + idx] as f32 * gain).round() as i32;
                    accum[idx] = accum[idx].saturating_add(scaled);
                }
            }
            entry.offset += count;
            if entry.offset >= entry.samples.len() {
                queue.remove(i);
            } else {
                i += 1;
            }
        }

        if collect {
            accum
                .into_iter()
                .map(|v| v.clamp(i16::MIN as i32, i16::MAX as i32) as i16)
                .collect()
        } else {
            vec![0i16; frame_count]
        }
    }

    /// Mixes mono 48 kHz `mic`, interleaved stereo 48 kHz `loopback_stereo`, and any queued SFX
    /// into a `frame_count * 2` interleaved stereo Int16 buffer + normalized mic RMS (`0.0..=1.0`).
    pub fn mix_stereo_with_queued_sfx(
        &self,
        mic_mono: &[i16],
        loopback_stereo: &[i16],
        frame_count: usize,
        mode: AudioMode,
        include_sfx: bool,
    ) -> (Vec<i16>, f32) {
        let use_sfx = include_sfx
            && matches!(mode, AudioMode::MicSfx | AudioMode::MicInternalSfx);
        let sfx_mono = self.drain_sfx_mono(frame_count, use_sfx);
        mix_stereo_explicit(
            mic_mono,
            loopback_stereo,
            true,
            &sfx_mono,
            frame_count,
            mode,
            1.0,
            include_sfx,
        )
    }
}

/// Computes normalized RMS in `0.0..=1.0` for mono Int16 PCM samples.
pub fn compute_normalized_rms(samples: &[i16]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum_sq: f64 = samples
        .iter()
        .map(|&s| {
            let v = s as f64;
            v * v
        })
        .sum();
    let rms = (sum_sq / samples.len() as f64).sqrt();
    ((rms / 32_768.0) as f32).clamp(0.0, 1.0)
}

/// Pure function that mixes `mic` (mono), `loopback` (mono or interleaved stereo when
/// `loopback.len() == 2 * frames`), and `sfx` (mono) into an interleaved 48 kHz stereo Int16
/// buffer plus normalized mic RMS (`0.0..=1.0`). Saturates cleanly to `i16::MIN..=i16::MAX`.
pub fn mix_stereo_frame(
    mic: &[i16],
    loopback: &[i16],
    sfx: &[i16],
    mode: AudioMode,
    sfx_volume: f32,
    include_sfx: bool,
) -> (Vec<i16>, f32) {
    let base_mono = mic.len().max(sfx.len());
    let (frames, loopback_is_stereo) = if base_mono > 0 && loopback.len() == base_mono * 2 {
        (base_mono, true)
    } else {
        (base_mono.max(loopback.len()), false)
    };

    mix_stereo_explicit(
        mic,
        loopback,
        loopback_is_stereo,
        sfx,
        frames,
        mode,
        sfx_volume,
        include_sfx,
    )
}

#[allow(clippy::too_many_arguments)]
fn mix_stereo_explicit(
    mic: &[i16],
    loopback: &[i16],
    loopback_is_stereo: bool,
    sfx: &[i16],
    frames: usize,
    mode: AudioMode,
    sfx_volume: f32,
    include_sfx: bool,
) -> (Vec<i16>, f32) {
    let mic_rms = compute_normalized_rms(mic);
    if frames == 0 {
        return (Vec::new(), mic_rms);
    }

    let use_mic = matches!(
        mode,
        AudioMode::MicOnly | AudioMode::MicSfx | AudioMode::MicInternalSfx
    );
    let use_internal = matches!(mode, AudioMode::InternalOnly | AudioMode::MicInternalSfx);
    let use_sfx =
        include_sfx && matches!(mode, AudioMode::MicSfx | AudioMode::MicInternalSfx);
    let gain = if sfx_volume.is_finite() {
        sfx_volume.clamp(0.0, 2.0)
    } else {
        0.0
    };

    let mut out = vec![0i16; frames * 2];
    for i in 0..frames {
        let mut left: i32 = 0;
        let mut right: i32 = 0;

        if use_mic && i < mic.len() {
            let m = mic[i] as i32;
            left += m;
            right += m;
        }

        if use_internal {
            if loopback_is_stereo {
                let li = i * 2;
                if li < loopback.len() {
                    left += loopback[li] as i32;
                }
                if li + 1 < loopback.len() {
                    right += loopback[li + 1] as i32;
                }
            } else if i < loopback.len() {
                let lb = loopback[i] as i32;
                left += lb;
                right += lb;
            }
        }

        if use_sfx && i < sfx.len() {
            let s = (sfx[i] as f32 * gain).round() as i32;
            left += s;
            right += s;
        }

        out[i * 2] = left.clamp(i16::MIN as i32, i16::MAX as i32) as i16;
        out[i * 2 + 1] = right.clamp(i16::MIN as i32, i16::MAX as i32) as i16;
    }

    (out, mic_rms)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_pcm_mixer_modes_clipping_and_rms() {
        let mic = vec![10_000i16; 64];
        let loopback = vec![4_000i16; 64];
        let sfx = vec![2_000i16; 64];

        // MicInternalSfx with SFX enabled
        let (out_all, rms_all) =
            mix_stereo_frame(&mic, &loopback, &sfx, AudioMode::MicInternalSfx, 0.5, true);
        assert_eq!(out_all.len(), 128);
        assert_eq!(out_all[0], 15_000);
        assert_eq!(out_all[1], 15_000);
        assert!((0.0..=1.0).contains(&rms_all) && rms_all > 0.25);

        // include_sfx = false mutes SFX from mix
        let (out_no_sfx, _) = mix_stereo_frame(
            &mic,
            &loopback,
            &sfx,
            AudioMode::MicInternalSfx,
            0.5,
            false,
        );
        assert_eq!(out_no_sfx[0], 14_000);

        // MicSfx excludes loopback
        let (out_mic_sfx, _) =
            mix_stereo_frame(&mic, &loopback, &sfx, AudioMode::MicSfx, 0.5, true);
        assert_eq!(out_mic_sfx[0], 11_000);

        // MicOnly excludes loopback and SFX
        let (out_mic_only, _) =
            mix_stereo_frame(&mic, &loopback, &sfx, AudioMode::MicOnly, 0.5, true);
        assert_eq!(out_mic_only[0], 10_000);

        // InternalOnly includes loopback only
        let (out_internal, _) =
            mix_stereo_frame(&mic, &loopback, &sfx, AudioMode::InternalOnly, 0.5, true);
        assert_eq!(out_internal[0], 4_000);

        // Mute outputs silence
        let (out_mute, _) = mix_stereo_frame(&mic, &loopback, &sfx, AudioMode::Mute, 0.5, true);
        assert!(out_mute.iter().all(|&s| s == 0));

        // Loud inputs saturate cleanly to i16::MAX / i16::MIN without wrap-around
        let loud_pos = vec![30_000i16; 16];
        let (sat_pos, rms_pos) = mix_stereo_frame(
            &loud_pos,
            &loud_pos,
            &loud_pos,
            AudioMode::MicInternalSfx,
            1.0,
            true,
        );
        assert_eq!(sat_pos[0], i16::MAX);
        assert!((0.0..=1.0).contains(&rms_pos));

        let loud_neg = vec![-30_000i16; 16];
        let (sat_neg, rms_neg) = mix_stereo_frame(
            &loud_neg,
            &loud_neg,
            &loud_neg,
            AudioMode::MicInternalSfx,
            1.0,
            true,
        );
        assert_eq!(sat_neg[0], i16::MIN);
        assert!((0.0..=1.0).contains(&rms_neg));

        // Interleaved stereo loopback preserves distinct L/R channels
        let mut stereo_lb = Vec::with_capacity(128);
        for _ in 0..64 {
            stereo_lb.push(1_000);
            stereo_lb.push(-1_000);
        }
        let (out_stereo, _) = mix_stereo_frame(
            &mic,
            &stereo_lb,
            &sfx,
            AudioMode::MicInternalSfx,
            0.5,
            true,
        );
        assert_eq!(out_stereo.len(), 128);
        assert_eq!(out_stereo[0], 12_000);
        assert_eq!(out_stereo[1], 10_000);

        // Stateful queued SFX mixer drains cleanly across chunks
        let mixer = PcmAudioMixer::new();
        mixer.enqueue_sfx(vec![4_000i16; 10], 0.5);
        let (chunk1, _) = mixer.mix_stereo_with_queued_sfx(
            &[0i16; 6],
            &[0i16; 12],
            6,
            AudioMode::MicSfx,
            true,
        );
        assert_eq!(chunk1[0], 2_000);
        let (chunk2, _) = mixer.mix_stereo_with_queued_sfx(
            &[0i16; 6],
            &[0i16; 12],
            6,
            AudioMode::MicSfx,
            true,
        );
        assert_eq!(chunk2[0], 2_000);
        assert_eq!(chunk2[8], 0); // remaining 4 frames exhausted, tail is 0
    }
}
