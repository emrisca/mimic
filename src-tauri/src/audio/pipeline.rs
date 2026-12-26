//! Mic -> Core -> virtual cable, plus an optional copy to the headphones.
use super::{core::Core, resample};
use crate::engine::RATE;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{mpsc, Arc, Mutex};

const BLOCK: usize = 480;
/// More than this waiting means a device clock is drifting: drop back to LOW.
const HIGH: usize = BLOCK * 6;
const LOW: usize = BLOCK * 2;
/// Waiting audio needed before playback starts, so small timing wobbles are absorbed.
const CUSHION: usize = BLOCK * 3;

type Queue = Arc<Mutex<VecDeque<f32>>>;

/// Loudest recent sample on each side, for the meters.
#[derive(Default)]
pub struct Levels {
    input: AtomicU32,
    output: AtomicU32,
}

impl Levels {
    fn raise(slot: &AtomicU32, block: &[f32]) {
        let peak = block.iter().fold(0f32, |m, v| m.max(v.abs()));
        if peak > f32::from_bits(slot.load(Ordering::Relaxed)) {
            slot.store(peak.to_bits(), Ordering::Relaxed);
        }
    }
    /// (input, output) since the last call.
    pub fn take(&self) -> (f32, f32) {
        let take = |slot: &AtomicU32| f32::from_bits(slot.swap(0, Ordering::Relaxed));
        (take(&self.input), take(&self.output))
    }
}

#[derive(Clone, serde::Serialize)]
pub struct Devices {
    pub inputs: Vec<String>,
    pub outputs: Vec<String>,
}

fn name_of(device: &cpal::Device) -> Option<String> {
    device.description().ok().map(|d| d.name().to_string())
}

pub fn list_devices() -> Devices {
    let host = cpal::default_host();
    Devices {
        inputs: host.input_devices().map(|all| all.filter_map(|d| name_of(&d)).collect()).unwrap_or_default(),
        outputs: host.output_devices().map(|all| all.filter_map(|d| name_of(&d)).collect()).unwrap_or_default(),
    }
}

pub fn monitor_for<'a>(output: &str, monitor: Option<&'a str>) -> Option<&'a str> {
    monitor.filter(|m| *m != output)
}

fn find(input: bool, name: &str) -> Result<cpal::Device, String> {
    let host = cpal::default_host();
    let mut all = if input { host.input_devices() } else { host.output_devices() }.map_err(|e| e.to_string())?;
    all.find(|d| name_of(d).as_deref() == Some(name))
        .ok_or_else(|| format!("Can't find the {} \"{name}\". Is it plugged in?", if input { "microphone" } else { "output" }))
}

fn push(queue: &Queue, samples: &[f32]) {
    let mut q = queue.lock().unwrap();
    q.extend(samples);
    if q.len() > HIGH {
        let extra = q.len() - LOW;
        q.drain(..extra);
    }
}

/// Fill a device buffer, pulling 48 kHz mono blocks from `next` as needed.
fn feed(out: &mut [f32], channels: usize, resampler: &mut resample::Resampler, ready: &mut VecDeque<f32>,
        mut next: impl FnMut() -> [f32; BLOCK]) {
    let frames = out.len() / channels;
    let mut made = Vec::new();
    while ready.len() < frames {
        made.clear();
        resampler.push(&next(), &mut made);
        ready.extend(&made);
    }
    for frame in out.chunks_mut(channels) {
        frame.fill(ready.pop_front().unwrap_or(0.0));
    }
}

fn block_from(queue: &Queue, primed: &mut bool) -> [f32; BLOCK] {
    let mut block = [0.0; BLOCK];
    let mut q = queue.lock().unwrap();
    *primed = q.len() >= if *primed { BLOCK } else { CUSHION };
    if *primed {
        for (slot, v) in block.iter_mut().zip(q.drain(..BLOCK)) {
            *slot = v;
        }
    }
    block
}

fn report<E: Fn(String)>(on_error: E, name: String) -> impl FnMut(cpal::Error) {
    move |error: cpal::Error| {
        use cpal::ErrorKind::*;
        if matches!(error.kind(), DeviceNotAvailable | StreamInvalidated | BackendError) {
            on_error(format!("\"{name}\" stopped working: {error}"));
        }
    }
}

fn open(core: Arc<Mutex<Core>>, input: &str, output: &str, monitor: Option<&str>, levels: Arc<Levels>,
        on_error: impl Fn(String) + Send + Clone + 'static) -> Result<Vec<cpal::Stream>, String> {
    let mic = find(true, input)?;
    let speaker = find(false, output)?;
    let monitor_device = monitor_for(output, monitor).map(|m| find(false, m).map(|d| (d, m.to_string()))).transpose()?;

    let captured: Queue = Default::default();
    let heard: Queue = Default::default();
    let mut streams = Vec::new();

    {
        let config = mic.default_input_config().map_err(|e| format!("{input}: {e}"))?;
        let channels = config.channels() as usize;
        let mut resampler = resample::Resampler::new(config.sample_rate(), RATE);
        let (queue, levels) = (captured.clone(), levels.clone());
        streams.push(mic.build_input_stream(config.config(), move |data: &[f32], _: &_| {
            let mut block = Vec::new();
            resampler.push(&resample::mono(data, channels), &mut block);
            Levels::raise(&levels.input, &block);
            push(&queue, &block);
        }, report(on_error.clone(), input.to_string()), None).map_err(|e| format!("{input}: {e}"))?);
    }
    {
        let config = speaker.default_output_config().map_err(|e| format!("{output}: {e}"))?;
        let channels = config.channels() as usize;
        let mut resampler = resample::Resampler::new(RATE, config.sample_rate());
        let mut ready = VecDeque::new();
        let mut primed = false;
        let mut limiter = crate::engine::cleanup::Limiter::new();
        let (captured, heard, monitoring) = (captured.clone(), heard.clone(), monitor_device.is_some());
        streams.push(speaker.build_output_stream(config.config(), move |out: &mut [f32], _: &_| {
            feed(out, channels, &mut resampler, &mut ready, || {
                let mut block = block_from(&captured, &mut primed);
                let mut phones = [0.0; BLOCK];
                core.lock().unwrap().render(&mut block, &mut phones);
                limiter.process(&mut block);
                Levels::raise(&levels.output, &block);
                if monitoring {
                    push(&heard, &phones);
                }
                block
            });
        }, report(on_error.clone(), output.to_string()), None).map_err(|e| format!("{output}: {e}"))?);
    }
    if let Some((device, name)) = monitor_device {
        let config = device.default_output_config().map_err(|e| format!("{name}: {e}"))?;
        let channels = config.channels() as usize;
        let mut resampler = resample::Resampler::new(RATE, config.sample_rate());
        let mut ready = VecDeque::new();
        let mut primed = false;
        streams.push(device.build_output_stream(config.config(), move |out: &mut [f32], _: &_| {
            feed(out, channels, &mut resampler, &mut ready, || block_from(&heard, &mut primed));
        }, report(on_error, name.clone()), None).map_err(|e| format!("{name}: {e}"))?);
    }
    for stream in &streams {
        stream.play().map_err(|e| e.to_string())?;
    }
    Ok(streams)
}

const MAX_TAKE: usize = RATE as usize * 120;
fn keep(take: &mut Vec<f32>, block: &[f32]) {
    let room = MAX_TAKE.saturating_sub(take.len());
    take.extend_from_slice(&block[..block.len().min(room)]);
}

/// A recording in progress, from a microphone or from whatever an output device is playing.
pub struct Recorder {
    take: Arc<Mutex<Vec<f32>>>,
    stop: mpsc::Sender<()>,
    thread: std::thread::JoinHandle<()>,
}

impl Recorder {
    /// Stop and hand back what was heard, as mono 48 kHz.
    pub fn finish(self) -> Vec<f32> {
        let _ = self.stop.send(());
        let _ = self.thread.join();
        std::mem::take(&mut *self.take.lock().unwrap())
    }
}

/// `loopback` records what the output device `name` plays; otherwise `name` is a microphone.
pub fn record(name: &str, loopback: bool) -> Result<Recorder, String> {
    let name = name.to_string();
    let take: Arc<Mutex<Vec<f32>>> = Default::default();
    let (stop, stopped) = mpsc::channel();
    let (opened, result) = mpsc::channel();
    let shared = take.clone();
    let thread = std::thread::spawn(move || {
        let open = || -> Result<cpal::Stream, String> {
            let device = find(!loopback, &name)?;
            // Opening an input stream on an output device is how WASAPI records what it plays.
            let config = if loopback { device.default_output_config() } else { device.default_input_config() }
                .map_err(|e| format!("{name}: {e}"))?;
            let channels = config.channels() as usize;
            let mut resampler = resample::Resampler::new(config.sample_rate(), RATE);
            let stream = device.build_input_stream(config.config(), move |data: &[f32], _: &_| {
                let mut block = Vec::new();
                resampler.push(&resample::mono(data, channels), &mut block);
                keep(&mut shared.lock().unwrap(), &block);
            }, |_| {}, None).map_err(|e| format!("{name}: {e}"))?;
            stream.play().map_err(|e| e.to_string())?;
            Ok(stream)
        };
        match open() {
            Ok(_stream) => {
                let _ = opened.send(Ok(()));
                let _ = stopped.recv();
            }
            Err(error) => {
                let _ = opened.send(Err(error));
            }
        }
    });
    result.recv().map_err(|_| "The recording thread stopped".to_string())??;
    Ok(Recorder { take, stop, thread })
}

/// Streams live on their own thread until this is dropped.
pub struct Running {
    stop: mpsc::Sender<()>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

pub fn start(core: Arc<Mutex<Core>>, input: &str, output: &str, monitor: Option<&str>, levels: Arc<Levels>,
             on_error: impl Fn(String) + Send + Clone + 'static) -> Result<Running, String> {
    let (input, output, monitor) = (input.to_string(), output.to_string(), monitor.map(str::to_string));
    let (stop, stopped) = mpsc::channel();
    let (opened, result) = mpsc::channel();
    let thread = std::thread::spawn(move || {
        match open(core, &input, &output, monitor.as_deref(), levels, on_error) {
            Ok(_streams) => {
                let _ = opened.send(Ok(()));
                let _ = stopped.recv();
            }
            Err(error) => {
                let _ = opened.send(Err(error));
            }
        }
    });
    result.recv().map_err(|_| "The audio thread stopped".to_string())??;
    Ok(Running { stop, thread: Some(thread) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{Params, Preset};

    #[test]
    fn hearing_yourself_on_the_output_device_is_not_doubled() {
        assert_eq!(monitor_for("Headphones", Some("Headphones")), None);
        assert_eq!(monitor_for("CABLE Input", Some("Headphones")), Some("Headphones"));
        assert_eq!(monitor_for("CABLE Input", None), None);
    }
    #[test]
    fn a_missing_device_is_named() {
        let core = Arc::new(Mutex::new(Core::new(Params::for_preset(Preset::Normal))));
        let error = start(core, "No Such Mic 123", "CABLE Input", None, Default::default(), |_| {}).err().unwrap();
        assert!(error.contains("No Such Mic 123"), "{error}");
    }
    #[test]
    fn playback_waits_for_a_cushion_so_jitter_does_not_click() {
        let queue: Queue = Default::default();
        let mut primed = false;
        push(&queue, &[0.5; BLOCK]);
        assert_eq!(block_from(&queue, &mut primed)[0], 0.0, "one block is not enough to start");
        push(&queue, &[0.5; BLOCK * 2]);
        assert_eq!(block_from(&queue, &mut primed)[0], 0.5);
        assert_eq!(block_from(&queue, &mut primed)[0], 0.5);
        assert_eq!(block_from(&queue, &mut primed)[0], 0.5);
        assert_eq!(block_from(&queue, &mut primed)[0], 0.0);
        push(&queue, &[0.5; BLOCK]);
        assert_eq!(block_from(&queue, &mut primed)[0], 0.0, "after running dry, build the cushion again");
    }
    #[test]
    fn a_recording_stops_growing_at_its_limit() {
        let mut take = vec![0.0; MAX_TAKE - 2];
        keep(&mut take, &[0.1; 10]);
        assert_eq!(take.len(), MAX_TAKE);
    }
}
