use super::{cleanup::Cleanup, pitch::PitchShifter, VoiceEngine, RATE};
use std::f32::consts::TAU;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Preset { Normal, Deep, High, Robot, Radio, Monster }

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Params {
    pub preset: Preset,
    pub semitones: f32,
    pub strength: f32,
    /// Quieter than this is silenced. -100 or lower turns the gate off.
    pub gate_db: f32,
    /// Spud's low cut, EQ and compressor on the mic.
    #[serde(default = "yes")]
    pub cleanup: bool,
}

fn yes() -> bool {
    true
}

/// High-pass or low-pass, one second-order section.
#[derive(Default)]
struct Biquad { b: [f32; 3], a: [f32; 2], z: [f32; 2] }
impl Biquad {
    fn new(hz: f32, high: bool) -> Self {
        let w = TAU * hz / RATE as f32;
        let (sin, cos) = w.sin_cos();
        let alpha = sin / std::f32::consts::SQRT_2;
        let a0 = 1.0 + alpha;
        let edge = if high { (1.0 + cos) / 2.0 } else { (1.0 - cos) / 2.0 };
        let middle = if high { -(1.0 + cos) } else { 1.0 - cos };
        Biquad { b: [edge / a0, middle / a0, edge / a0], a: [-2.0 * cos / a0, (1.0 - alpha) / a0], z: [0.0; 2] }
    }
    fn run(&mut self, x: f32) -> f32 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

pub struct Effects {
    params: Params,
    shifter: PitchShifter,
    low_cut: Biquad,
    high_cut: Biquad,
    carrier: f32,
    cleanup: Cleanup,
}

impl Effects {
    pub fn new(params: Params) -> Self {
        Self {
            params,
            shifter: PitchShifter::new(),
            low_cut: Biquad::new(300.0, true),
            high_cut: Biquad::new(3000.0, false),
            carrier: 0.0,
            cleanup: Cleanup::new(),
        }
    }
    pub fn set(&mut self, params: Params) {
        self.params = params;
    }
}

impl VoiceEngine for Effects {
    fn process(&mut self, block: &mut [f32]) {
        let p = self.params;
        self.cleanup.process(block, p.gate_db, p.cleanup);
        let ratio = 2f32.powf(p.semitones / 12.0);
        let strength = p.strength.clamp(0.0, 1.0);
        for sample in block {
            let dry = *sample;
            let shifted = self.shifter.process(dry, ratio);
            let voice = if p.semitones == 0.0 { dry } else { shifted };
            let wet = match p.preset {
                Preset::Robot => {
                    self.carrier = (self.carrier + 50.0 / RATE as f32).fract();
                    voice * (TAU * self.carrier).sin() * 1.4
                }
                Preset::Radio => (self.high_cut.run(self.low_cut.run(voice)) * 3.0).tanh(),
                Preset::Monster => (voice * 2.5).tanh(),
                _ => voice,
            };
            // The limiter after the mix holds the ceiling; flattening peaks here would distort.
            *sample = (voice + (wet - voice) * strength).clamp(-4.0, 4.0);
        }
    }
}

impl Params {
    pub fn for_preset(preset: Preset) -> Self {
        let semitones = match preset {
            Preset::Deep => -5.0,
            Preset::High => 5.0,
            Preset::Monster => -7.0,
            _ => 0.0,
        };
        Params { preset, semitones, strength: 1.0, gate_db: -100.0, cleanup: false }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(hz: f32, amp: f32, n: usize) -> Vec<f32> {
        (0..n).map(|i| amp * (TAU * hz * i as f32 / RATE as f32).sin()).collect()
    }
    /// Strongest frequency between 100 and 1200 Hz.
    fn dominant(x: &[f32]) -> f32 {
        let power = |hz: f32| {
            let (mut re, mut im) = (0.0, 0.0);
            for (i, v) in x.iter().enumerate() {
                let w = 0.5 - 0.5 * (TAU * i as f32 / x.len() as f32).cos();
                let a = TAU * hz * i as f32 / RATE as f32;
                re += v * w * a.cos();
                im += v * w * a.sin();
            }
            re * re + im * im
        };
        (100..=1200).map(|h| h as f32).max_by(|a, b| power(*a).total_cmp(&power(*b))).unwrap()
    }
    fn params(preset: Preset, semitones: f32, gate_db: f32) -> Params {
        Params { preset, semitones, strength: 1.0, gate_db, cleanup: false }
    }
    fn run(p: Params, input: &[f32]) -> Vec<f32> {
        let mut fx = Effects::new(p);
        let mut out = input.to_vec();
        for block in out.chunks_mut(480) { fx.process(block); }
        out
    }

    #[test]
    fn an_octave_up_doubles_the_pitch() {
        let out = run(params(Preset::Normal, 12.0, -100.0), &sine(440.0, 0.5, 48_000));
        let hz = dominant(&out[24_000..]);
        assert!((hz - 880.0).abs() < 880.0 * 0.03, "{hz}");
    }
    #[test]
    fn an_octave_down_halves_the_pitch() {
        let out = run(params(Preset::Normal, -12.0, -100.0), &sine(440.0, 0.5, 48_000));
        let hz = dominant(&out[24_000..]);
        assert!((hz - 220.0).abs() < 220.0 * 0.03, "{hz}");
    }
    #[test]
    fn normal_leaves_the_voice_alone() {
        let input = sine(440.0, 0.5, 4800);
        let out = run(params(Preset::Normal, 0.0, -100.0), &input);
        assert!(input.iter().zip(&out).all(|(a, b)| (a - b).abs() < 1e-6));
    }
    #[test]
    fn gate_silences_background_noise_but_not_speech() {
        let quiet = run(params(Preset::Normal, 0.0, -50.0), &sine(440.0, 0.000316, 4800));
        assert!(quiet.iter().all(|v| v.abs() < 1e-4));
        let loud = run(params(Preset::Normal, 0.0, -50.0), &sine(440.0, 0.5, 4800));
        assert!(loud[2400..].iter().any(|v| v.abs() > 0.4));
    }
    #[test]
    fn every_preset_stays_in_range_and_is_audible() {
        for preset in [Preset::Normal, Preset::Deep, Preset::High, Preset::Robot, Preset::Radio, Preset::Monster] {
            let mut out = run(Params::for_preset(preset), &sine(440.0, 1.0, 24_000));
            crate::engine::cleanup::Limiter::new().process(&mut out); // what actually leaves the app
            assert!(out.iter().all(|v| v.is_finite() && v.abs() <= 1.0), "{preset:?}");
            assert!(out[12_000..].iter().any(|v| v.abs() > 0.1), "{preset:?}");
        }
    }
}
