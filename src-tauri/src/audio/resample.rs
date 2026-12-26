/// Linear resampler that keeps its place between blocks, so it never drifts.
pub struct Resampler {
    step: f64,
    pos: f64,
    last: f32,
}

impl Resampler {
    pub fn new(from: u32, to: u32) -> Self {
        Self { step: from as f64 / to as f64, pos: 0.0, last: 0.0 }
    }

    pub fn push(&mut self, input: &[f32], out: &mut Vec<f32>) {
        // Position 0 is the last sample of the previous block, 1 is input[0].
        while self.pos < input.len() as f64 {
            let i = self.pos as usize;
            let frac = (self.pos - i as f64) as f32;
            let a = if i == 0 { self.last } else { input[i - 1] };
            out.push(a + (input[i] - a) * frac);
            self.pos += self.step;
        }
        self.pos -= input.len() as f64;
        if let Some(&v) = input.last() {
            self.last = v;
        }
    }
}

pub fn mono(data: &[f32], channels: usize) -> Vec<f32> {
    data.chunks_exact(channels.max(1)).map(|f| f.iter().sum::<f32>() / f.len() as f32).collect()
}

pub fn to_mono_48k(data: &[f32], channels: usize, rate: u32) -> Vec<f32> {
    // The streaming resampler runs one sample behind, which would cut the end off a whole clip.
    if rate == crate::engine::RATE {
        return mono(data, channels);
    }
    let mut out = Vec::new();
    Resampler::new(rate, crate::engine::RATE).push(&mono(data, channels), &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;

    fn stereo(hz: f32, rate: u32) -> Vec<f32> {
        (0..rate).flat_map(|i| { let v = (TAU * hz * i as f32 / rate as f32).sin(); [v, v] }).collect()
    }
    fn cycles(x: &[f32]) -> usize { x.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count() }

    #[test]
    fn a_second_of_stereo_44100_becomes_a_second_of_mono_48000() {
        let out = to_mono_48k(&stereo(440.0, 44_100), 2, 44_100);
        assert!((out.len() as i64 - 48_000).abs() <= 480, "{}", out.len());
        assert!((cycles(&out) as f32 - 440.0).abs() <= 4.4, "{}", cycles(&out));
    }
    #[test]
    fn small_blocks_do_not_drift() {
        let input = mono(&stereo(440.0, 44_100), 2);
        let mut r = Resampler::new(44_100, 48_000);
        let mut out = Vec::new();
        for block in input.chunks(441) { r.push(block, &mut out); }
        assert!((out.len() as i64 - 48_000).abs() <= 2, "{}", out.len());
    }
}
