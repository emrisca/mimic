use crate::engine::{Effects, Params, VoiceEngine};
use std::sync::Arc;

/// Everything that turns a mic block into what others hear. Knows nothing about devices.
pub struct Core {
    pub bypass: bool,
    pub mute: bool,
    pub hear_voice: bool,
    pub hear_clips: bool,
    params: Params,
    engine: Effects,
    clips: Vec<(Arc<Vec<f32>>, usize)>,
}

impl Core {
    pub fn new(params: Params) -> Self {
        Self { bypass: false, mute: false, hear_voice: false, hear_clips: false, params, engine: Effects::new(params), clips: Vec::new() }
    }
    pub fn set_params(&mut self, params: Params) {
        self.params = params;
        self.engine.set(params);
    }
    pub fn params(&self) -> Params {
        self.params
    }
    pub fn play(&mut self, clip: Arc<Vec<f32>>) {
        self.clips.push((clip, 0));
    }
    pub fn stop_clips(&mut self) {
        self.clips.clear();
    }
    pub fn playing(&self) -> usize {
        self.clips.len()
    }
    /// `block` goes to other people; `phones` is filled with the parts you asked to hear.
    pub fn render(&mut self, block: &mut [f32], phones: &mut [f32]) {
        if !self.bypass {
            self.engine.process(block);
        }
        if self.mute {
            block.fill(0.0);
        }
        for (ear, v) in phones.iter_mut().zip(block.iter()) {
            *ear = if self.hear_voice { *v } else { 0.0 };
        }
        for (clip, at) in &mut self.clips {
            for (out, v) in block.iter_mut().zip(&clip[*at..]) {
                *out += v;
            }
            if self.hear_clips {
                for (ear, v) in phones.iter_mut().zip(&clip[*at..]) {
                    *ear = (*ear + v).clamp(-1.0, 1.0);
                }
            }
            *at = (*at + block.len()).min(clip.len());
        }
        self.clips.retain(|(clip, at)| *at < clip.len());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Preset;

    fn core(preset: Preset) -> Core { Core::new(Params::for_preset(preset)) }

    #[test]
    fn a_loud_mix_is_left_whole_for_the_limiter() {
        let mut c = core(Preset::Normal);
        c.play(Arc::new(vec![0.25, 0.9]));
        let mut block = [0.5, 0.5, 0.5];
        c.render(&mut block, &mut [0.0; 64]);
        assert_eq!(block, [0.75, 1.4, 0.5]);
        assert_eq!(c.playing(), 0, "finished clips are dropped");
    }
    #[test]
    fn mute_silences_the_mic_but_not_clips() {
        let mut c = core(Preset::Normal);
        c.mute = true;
        c.play(Arc::new(vec![0.25]));
        let mut block = [0.5, 0.5];
        c.render(&mut block, &mut [0.0; 64]);
        assert_eq!(block, [0.25, 0.0]);
    }
    #[test]
    fn bypass_skips_the_effect() {
        let mut c = core(Preset::Robot);
        c.bypass = true;
        let mut block = [0.5; 64];
        c.render(&mut block, &mut [0.0; 64]);
        assert_eq!(block, [0.5; 64]);
    }
    #[test]
    fn stop_clips_drops_everything() {
        let mut c = core(Preset::Normal);
        c.play(Arc::new(vec![0.1; 100]));
        c.stop_clips();
        assert_eq!(c.playing(), 0);
    }
    #[test]
    fn headphones_get_only_what_is_switched_on() {
        let heard = |voice: bool, clips: bool| {
            let mut c = core(Preset::Normal);
            c.hear_voice = voice;
            c.hear_clips = clips;
            c.play(Arc::new(vec![0.25]));
            let (mut block, mut phones) = ([0.5], [9.0]);
            c.render(&mut block, &mut phones);
            assert_eq!(block, [0.75], "others always get both");
            phones[0]
        };
        assert_eq!(heard(false, false), 0.0);
        assert_eq!(heard(true, false), 0.5);
        assert_eq!(heard(false, true), 0.25);
        assert_eq!(heard(true, true), 0.75);
    }
}
