//! Delay-line pitch shifter: two read taps sweep a 40 ms window and crossfade.
use std::f32::consts::PI;

const WINDOW: f32 = 1920.0;
const SIZE: usize = 4096;

pub struct PitchShifter {
    buffer: [f32; SIZE],
    write: usize,
    phase: f32,
}

impl PitchShifter {
    pub fn new() -> Self {
        Self { buffer: [0.0; SIZE], write: 0, phase: 0.0 }
    }

    pub fn process(&mut self, x: f32, ratio: f32) -> f32 {
        self.buffer[self.write] = x;
        self.phase = (self.phase + (1.0 - ratio) / WINDOW).rem_euclid(1.0);
        let tap = |phase: f32| {
            let at = (self.write as f32 - (1.0 + phase * WINDOW)).rem_euclid(SIZE as f32);
            let i = at as usize % SIZE;
            let frac = at.fract();
            let sample = self.buffer[i] * (1.0 - frac) + self.buffer[(i + 1) % SIZE] * frac;
            sample * (PI * phase).sin().powi(2)
        };
        let out = tap(self.phase) + tap((self.phase + 0.5).fract());
        self.write = (self.write + 1) % SIZE;
        out
    }
}
