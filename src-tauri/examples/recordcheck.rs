//! Records the headphones and the mic for a moment and reports only how much arrived. Nothing is saved.
use mimic_lib::audio::pipeline::*;
fn main() {
    let d = list_devices();
    for (name, loopback) in [(d.outputs.iter().find(|n| n.starts_with("Headphones")), true), (d.inputs.iter().find(|n| n.contains("HyperX")), false)] {
        match record(name.expect("device"), loopback) {
            Ok(r) => { std::thread::sleep(std::time::Duration::from_secs(1)); let a = r.finish();
                println!("loopback={loopback}: {} samples, peak {:.4}", a.len(), a.iter().fold(0f32, |m, v| m.max(v.abs()))); }
            Err(e) => println!("loopback={loopback}: {e}"),
        }
    }
}
