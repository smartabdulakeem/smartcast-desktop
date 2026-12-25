use crate::storage::settings::SfxStyle;
use std::f64::consts::PI;

pub const SAMPLE_RATE: u32 = 48_000;

const CRISP_POP_MS: usize = 70;
const SOFT_POP_MS: usize = 90;
const WHOOSH_MS: usize = 140;
const WHOOSH_SEED: u64 = 0x5748_4F53;

/// Pure-Rust 48 kHz mono Int16 PCM sound-effect synthesizer — 1:1 port of Android `SfxSynthesizer.kt`
/// with zero external audio assets.
pub fn synthesize_sfx(style: SfxStyle) -> Vec<i16> {
    match style {
        SfxStyle::CrispPop => synthesize_pop(CRISP_POP_MS, 380.0, 920.0, 4.0, 5.5, 0.72),
        SfxStyle::SoftPop => synthesize_pop(SOFT_POP_MS, 260.0, 520.0, 10.0, 4.0, 0.56),
        SfxStyle::Whoosh => synthesize_whoosh(WHOOSH_MS, 0.65),
        SfxStyle::Off => Vec::new(),
    }
}

fn synthesize_pop(
    duration_ms: usize,
    start_hz: f64,
    end_hz: f64,
    attack_ms: f64,
    decay_rate: f64,
    amplitude: f64,
) -> Vec<i16> {
    let total_samples = (SAMPLE_RATE as usize * duration_ms) / 1000;
    let attack_samples = (SAMPLE_RATE as f64 * attack_ms / 1000.0).max(1.0);
    let mut out = Vec::with_capacity(total_samples);

    let mut phase = 0.0_f64;
    let two_pi = 2.0 * PI;
    let max_sample = i16::MAX as f64;
    let denom = total_samples.saturating_sub(1).max(1) as f64;

    for i in 0..total_samples {
        let progress = (i as f64) / denom;
        let freq = start_hz + (end_hz - start_hz) * progress;
        phase += two_pi * freq / SAMPLE_RATE as f64;

        let attack_env = (i as f64 / attack_samples).min(1.0);
        let decay_env = (-decay_rate * progress).exp();
        // Smooth cosine end taper over the final 10% so the tail returns cleanly to zero.
        let end_taper = if progress > 0.9 {
            0.5 * (1.0 + (PI * (progress - 0.9) / 0.1).cos())
        } else {
            1.0
        };

        let sample = phase.sin() * attack_env * decay_env * end_taper * amplitude * max_sample;
        let clamped = sample
            .round()
            .clamp(i16::MIN as f64, i16::MAX as f64) as i16;
        out.push(clamped);
    }

    out
}

/// Deterministic splitmix64 PRNG seeded with `WHOOSH_SEED` (`0x57484F53`) for repeatable noise bursts.
struct DeterministicRng {
    state: u64,
}

impl DeterministicRng {
    fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform f64 in `[-1.0, 1.0)`.
    fn next_signed_unit(&mut self) -> f64 {
        let unit = ((self.next_u64() >> 11) as f64) * (1.0 / ((1u64 << 53) as f64));
        unit * 2.0 - 1.0
    }
}

fn synthesize_whoosh(duration_ms: usize, amplitude: f64) -> Vec<i16> {
    let total_samples = (SAMPLE_RATE as usize * duration_ms) / 1000;
    let mut out = Vec::with_capacity(total_samples);
    let mut rng = DeterministicRng::new(WHOOSH_SEED);
    let max_sample = i16::MAX as f64;
    let denom = total_samples.saturating_sub(1).max(1) as f64;

    let mut low_pass = 0.0_f64;
    for i in 0..total_samples {
        let progress = (i as f64) / denom;
        // Bell envelope that starts and ends at exact zero.
        let bell = (PI * progress).sin().max(0.0).powf(1.4);
        // Sweep low-pass cutoff gently through the swell for an airy whoosh character.
        let alpha = 0.06 + 0.18 * bell;
        let white_noise = rng.next_signed_unit();
        low_pass += alpha * (white_noise - low_pass);

        // Smooth end taper over final 10% reinforces zero-click tail.
        let end_taper = if progress > 0.9 {
            0.5 * (1.0 + (PI * (progress - 0.9) / 0.1).cos())
        } else {
            1.0
        };

        let sample = (low_pass * 2.2) * bell * end_taper * amplitude * max_sample;
        let clamped = sample
            .round()
            .clamp(i16::MIN as f64, i16::MAX as f64) as i16;
        out.push(clamped);
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sfx_synthesizer_matches_android_durations_and_zero_tail() {
        let crisp = synthesize_sfx(SfxStyle::CrispPop);
        let soft = synthesize_sfx(SfxStyle::SoftPop);
        let whoosh = synthesize_sfx(SfxStyle::Whoosh);
        let off = synthesize_sfx(SfxStyle::Off);

        assert_eq!(crisp.len(), 3360);
        assert_eq!(soft.len(), 4320);
        assert_eq!(whoosh.len(), 6720);
        assert!(off.is_empty());

        // Non-silent peaks
        let peak = |buf: &[i16]| buf.iter().map(|&s| s.unsigned_abs()).max().unwrap_or(0);
        assert!(peak(&crisp) > 8_000, "crisp pop peak too low");
        assert!(peak(&soft) > 5_000, "soft pop peak too low");
        assert!(peak(&whoosh) > 3_000, "whoosh peak too low");

        // Final samples taper cleanly to ~0 (no click artifact)
        assert!(crisp.last().copied().unwrap().abs() <= 2);
        assert!(soft.last().copied().unwrap().abs() <= 2);
        assert!(whoosh.last().copied().unwrap().abs() <= 2);

        // Whoosh is deterministic across repeated calls
        assert_eq!(whoosh, synthesize_sfx(SfxStyle::Whoosh));
    }
}
