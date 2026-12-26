//! Plays a tone into a spare virtual cable (nobody hears it) and records it back through loopback.
use mimic_lib::{audio::{core::Core, pipeline::*}, engine::{Params, Preset}};
use std::sync::{Arc, Mutex};
fn main() {
    let d = list_devices();
    let spare = d.outputs.iter().find(|n| n.starts_with("CABLE-A Input")).expect("cable A");
    let mic = d.inputs.iter().find(|n| n.contains("HyperX")).expect("mic");
    let core = Arc::new(Mutex::new(Core::new(Params::for_preset(Preset::Normal))));
    core.lock().unwrap().mute = true;
    let _on = start(core.clone(), mic, spare, None, Default::default(), |_| {}).expect("start");
    let recorder = record(spare, true).expect("record");
    core.lock().unwrap().play(Arc::new((0..24000).map(|i| (i as f32 * 0.05).sin() * 0.2).collect()));
    std::thread::sleep(std::time::Duration::from_secs(1));
    let heard = recorder.finish();
    println!("recorded {} samples, peak {:.3}", heard.len(), heard.iter().fold(0f32, |m, v| m.max(v.abs())));
}
