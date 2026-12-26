//! Voice processing. Mono f32 at 48 kHz; nothing here knows about devices or the screen.
pub mod cleanup;
mod effects;
mod pitch;
pub use effects::{Effects, Params, Preset};

pub const RATE: u32 = 48_000;

/// One block in, the same block changed. Version 2's AI voice implements this too.
pub trait VoiceEngine: Send {
    fn process(&mut self, block: &mut [f32]);
}
