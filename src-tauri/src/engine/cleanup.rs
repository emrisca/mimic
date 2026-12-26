//! The microphone chain from Spud (github.com/emrisca/spud, src-tauri/src/mixer.rs), made mono:
//! low cut, gate, four-band EQ, compressor, and a look-ahead limiter. Values are Spud's mic defaults.

use super::RATE;
use std::collections::VecDeque;

fn from_db(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}
fn to_db(linear: f32) -> f32 {
    20.0 * linear.max(1e-7).log10()
}
/// Per-sample coefficient for a time constant in milliseconds.
fn glide(ms: f32) -> f32 {
    1.0 - (-1.0 / (ms / 1000.0 * RATE as f32)).exp()
}

#[derive(Clone, Copy)]
enum Shape { LowCut, LowShelf, Peak, HighShelf }

#[derive(Clone, Copy)]
struct Biquad { b: [f32; 3], a: [f32; 2], z: [f32; 2] }

impl Biquad {
    fn new(shape: Shape, hz: f32, gain_db: f32) -> Self {
        let a = 10f32.powf(gain_db / 40.0);
        let (sin, cos) = (std::f32::consts::TAU * hz / RATE as f32).sin_cos();
        let alpha = sin / (2.0 * 0.707);
        let root = 2.0 * a.sqrt() * alpha;
        let (b0, b1, b2, a0, a1, a2) = match shape {
            Shape::LowCut => ((1.0 + cos) * 0.5, -(1.0 + cos), (1.0 + cos) * 0.5, 1.0 + alpha, -2.0 * cos, 1.0 - alpha),
            Shape::LowShelf => (
                a * ((a + 1.0) - (a - 1.0) * cos + root),
                2.0 * a * ((a - 1.0) - (a + 1.0) * cos),
                a * ((a + 1.0) - (a - 1.0) * cos - root),
                (a + 1.0) + (a - 1.0) * cos + root,
                -2.0 * ((a - 1.0) + (a + 1.0) * cos),
                (a + 1.0) + (a - 1.0) * cos - root,
            ),
            Shape::HighShelf => (
                a * ((a + 1.0) + (a - 1.0) * cos + root),
                -2.0 * a * ((a - 1.0) + (a + 1.0) * cos),
                a * ((a + 1.0) + (a - 1.0) * cos - root),
                (a + 1.0) - (a - 1.0) * cos + root,
                2.0 * ((a - 1.0) - (a + 1.0) * cos),
                (a + 1.0) - (a - 1.0) * cos - root,
            ),
            Shape::Peak => (1.0 + alpha * a, -2.0 * cos, 1.0 - alpha * a, 1.0 + alpha / a, -2.0 * cos, 1.0 - alpha / a),
        };
        Biquad { b: [b0 / a0, b1 / a0, b2 / a0], a: [a1 / a0, a2 / a0], z: [0.0; 2] }
    }
    fn run(&mut self, x: f32) -> f32 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

/// Low cut, then the gate, then the EQ bands, then the compressor.
pub struct Cleanup {
    cut: Biquad,
    bands: [Biquad; 4],
    detector: f32,
    openness: f32,
    holding: f32,
    level_db: f32,
}

impl Cleanup {
    pub fn new() -> Self {
        Cleanup {
            cut: Biquad::new(Shape::LowCut, 90.0, 0.0),
            bands: [
                Biquad::new(Shape::LowShelf, 120.0, -2.0),
                Biquad::new(Shape::Peak, 350.0, -3.0),
                Biquad::new(Shape::Peak, 1_000.0, 1.5),
                Biquad::new(Shape::HighShelf, 6_000.0, 2.0),
            ],
            detector: 0.0,
            openness: from_db(-50.0), // starts shut, opens within 3 ms of speech
            holding: 0.0,
            level_db: -140.0,
        }
    }

    /// The gate follows `gate_db` (-100 or lower is off). `on` adds the cut, EQ and compressor.
    pub fn process(&mut self, block: &mut [f32], gate_db: f32, on: bool) {
        let gated = gate_db > -100.0;
        let threshold = from_db(gate_db);
        let (rise, fall, open, close) = (glide(1.0), glide(30.0), glide(3.0), glide(200.0));
        let shut = from_db(-50.0);
        let (attack, release) = (glide(10.0), glide(150.0));
        for sample in block {
            let mut x = if on { self.cut.run(*sample) } else { *sample };
            if gated {
                let key = x.abs();
                self.detector += (key - self.detector) * if key > self.detector { rise } else { fall };
                let speaking = self.detector > threshold;
                if speaking {
                    self.holding = 220.0 * RATE as f32 / 1000.0;
                } else if self.holding > 0.0 {
                    self.holding -= 1.0;
                }
                let target = if speaking || self.holding > 0.0 { 1.0 } else { shut };
                self.openness += (target - self.openness) * if target > self.openness { open } else { close };
                x *= self.openness;
            }
            if on {
                for band in &mut self.bands {
                    x = band.run(x);
                }
                let key = to_db(x.abs());
                self.level_db += (key - self.level_db) * if key > self.level_db { attack } else { release };
                // Threshold -18 dB, ratio 3, knee 6 dB, makeup +3 dB.
                let (over, half, slope) = (self.level_db + 18.0, 3.0, 1.0 - 1.0 / 3.0);
                let reduction = if over <= -half {
                    0.0
                } else if over >= half {
                    over * slope
                } else {
                    slope * (over + half).powi(2) / 12.0
                };
                x *= from_db(3.0 - reduction);
            }
            *sample = x;
        }
    }
}

const AHEAD: usize = 240;

/// Turns the level down 5 ms before a peak arrives, so nothing leaves clipped.
pub struct Limiter {
    delay: [f32; AHEAD],
    smooth: [f32; AHEAD],
    smooth_sum: f64,
    window: VecDeque<(u64, f32)>,
    cursor: usize,
    frame: u64,
    env: f32,
}

impl Limiter {
    pub fn new() -> Self {
        Limiter { delay: [0.0; AHEAD], smooth: [1.0; AHEAD], smooth_sum: AHEAD as f64,
            window: VecDeque::with_capacity(AHEAD + 2), cursor: 0, frame: 0, env: 1.0 }
    }

    pub fn process(&mut self, block: &mut [f32]) {
        let ceiling = from_db(-0.3);
        let release = glide(80.0);
        for sample in block {
            let need = if sample.abs() > ceiling { ceiling / sample.abs() } else { 1.0 };
            while self.window.back().is_some_and(|last| last.1 >= need) {
                self.window.pop_back();
            }
            self.window.push_back((self.frame + AHEAD as u64, need));
            while self.window.front().is_some_and(|first| first.0 < self.frame) {
                self.window.pop_front();
            }
            let required = self.window.front().map_or(1.0, |first| first.1);
            self.env = (self.env + (1.0 - self.env) * release).min(required);
            self.smooth_sum += self.env as f64 - self.smooth[self.cursor] as f64;
            self.smooth[self.cursor] = self.env;
            let gain = (self.smooth_sum / AHEAD as f64).clamp(0.0, 1.0) as f32;
            let delayed = std::mem::replace(&mut self.delay[self.cursor], *sample);
            self.cursor = (self.cursor + 1) % AHEAD;
            self.frame += 1;
            *sample = delayed * gain;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;

    fn sine(hz: f32, amp: f32) -> Vec<f32> {
        (0..48_000).map(|i| amp * (TAU * hz * i as f32 / 48_000.0).sin()).collect()
    }
    fn cleaned(hz: f32, amp: f32) -> f32 {
        let (mut chain, mut x) = (Cleanup::new(), sine(hz, amp));
        for block in x.chunks_mut(480) { chain.process(block, -100.0, true); }
        x[24_000..].iter().fold(0f32, |m, v| m.max(v.abs()))
    }
    #[test]
    fn rumble_is_removed_but_speech_stays() {
        assert!(cleaned(30.0, 0.05) < 0.015, "{}", cleaned(30.0, 0.05));
        assert!(cleaned(1000.0, 0.05) > 0.05, "{}", cleaned(1000.0, 0.05));
    }
    #[test]
    fn loud_and_quiet_speech_end_up_closer_together() {
        let ratio = cleaned(1000.0, 0.8) / cleaned(1000.0, 0.05);
        assert!(ratio < 9.0, "16 times apart going in, {ratio} coming out");
    }
    #[test]
    fn the_limiter_never_lets_a_peak_past_the_ceiling() {
        let (mut limit, mut x) = (Limiter::new(), sine(440.0, 1.5));
        for block in x.chunks_mut(480) { limit.process(block); }
        assert!(x.iter().all(|v| v.abs() <= 0.967), "{}", x.iter().fold(0f32, |m, v| m.max(v.abs())));
        assert!(x[24_000..].iter().any(|v| v.abs() > 0.9));
    }
}
