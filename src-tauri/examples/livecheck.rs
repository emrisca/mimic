use mimic_lib::{audio::{core::Core, pipeline::*}, engine::{Params, Preset}};
use std::sync::{Arc, Mutex};
fn main() {
    let d = list_devices();
    println!("inputs: {:?}\noutputs: {:?}", d.inputs, d.outputs);
    let mic = d.inputs.iter().find(|n| n.contains("HyperX")).expect("headset mic");
    let cable = d.outputs.iter().find(|n| n.starts_with("CABLE Input")).expect("cable");
    let core = Arc::new(Mutex::new(Core::new(Params::for_preset(Preset::Deep))));
    let levels = Arc::new(Levels::default());
    core.lock().unwrap().play(Arc::new((0..48000).map(|i| (i as f32 * 0.05).sin() * 0.2).collect()));
    let running = start(core.clone(), mic, cable, None, levels.clone(), |e| println!("error: {e}"));
    match running {
        Ok(_r) => { std::thread::sleep(std::time::Duration::from_millis(1500)); println!("levels (mic, out): {:?}, clips left: {}", levels.take(), core.lock().unwrap().playing()); }
        Err(e) => println!("failed: {e}"),
    }
}
