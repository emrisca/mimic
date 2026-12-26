//! Glue between the screen, hotkeys and the engine.
use crate::{audio::{core::Core, pipeline}, clips, engine::{Params, Preset}, settings::{self, Clip, FailedBinding, Settings}, studio};
use serde::Serialize;
use std::{path::PathBuf, sync::{Arc, Mutex}, time::Duration};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

pub struct App {
    core: Arc<Mutex<Core>>,
    levels: Arc<pipeline::Levels>,
    settings: Mutex<Settings>,
    running: Mutex<Option<pipeline::Running>>,
    failed: Mutex<Vec<FailedBinding>>,
    last_spoken: Mutex<Option<Vec<u8>>>,
    recorder: Mutex<Option<pipeline::Recorder>>,
    dir: PathBuf,
}

#[derive(Serialize, Clone)]
pub struct Snapshot {
    settings: Settings,
    devices: pipeline::Devices,
    running: bool,
    bypass: bool,
    mute: bool,
    recording: bool,
    failed_hotkeys: Vec<FailedBinding>,
}

impl App {
    fn settings_file(&self) -> PathBuf { self.dir.join("settings.json") }
    fn clips_dir(&self) -> PathBuf { self.dir.join("clips") }

    fn change(&self, edit: impl FnOnce(&mut Settings)) -> Result<(), String> {
        let mut s = self.settings.lock().unwrap();
        edit(&mut s);
        settings::save(&self.settings_file(), &s)
    }

    fn snapshot(&self) -> Snapshot {
        // One lock at a time, and none while asking Windows for devices: the audio callback needs `core`.
        let devices = pipeline::list_devices();
        let settings = self.settings.lock().unwrap().clone();
        let running = self.running.lock().unwrap().is_some();
        let (bypass, mute) = { let core = self.core.lock().unwrap(); (core.bypass, core.mute) };
        let failed_hotkeys = self.failed.lock().unwrap().clone();
        let recording = self.recorder.lock().unwrap().is_some();
        Snapshot { settings, devices, running, bypass, mute, recording, failed_hotkeys }
    }

    fn stop(&self) {
        // Dropping joins the audio thread, so let go of the lock first.
        let old = self.running.lock().unwrap().take();
        drop(old);
        self.core.lock().unwrap().stop_clips();
    }

    fn set_params(&self, params: Params) -> Result<(), String> {
        self.core.lock().unwrap().set_params(params);
        self.change(|s| s.params = params)
    }

    fn start(&self, app: &AppHandle) -> Result<(), String> {
        let s = self.settings.lock().unwrap().clone();
        let old = self.running.lock().unwrap().take();
        drop(old); // close the old streams before opening new ones
        // The headphone stream is always open, so the hear switches work instantly.
        let monitor = Some(s.headphones.as_str()).filter(|h| !h.is_empty());
        self.set_hear_flags(&s);
        let app = app.clone();
        let on_error = move |message: String| {
            let _ = app.emit("engine_error", message);
            let app = app.clone();
            // Streams can't be dropped from their own callback.
            std::thread::spawn(move || {
                app.state::<App>().stop();
                changed(&app);
            });
        };
        let open = |monitor, on_error| pipeline::start(self.core.clone(), &s.input, &s.output, monitor, self.levels.clone(), on_error);
        let new = match open(monitor, on_error.clone()) {
            // Missing headphones only matter if you asked to hear something.
            Err(_) if !s.hear_yourself && !s.hear_clips => open(None, on_error)?,
            result => result?,
        };
        *self.running.lock().unwrap() = Some(new);
        Ok(())
    }

    fn set_hear_flags(&self, s: &Settings) {
        let mut core = self.core.lock().unwrap();
        core.hear_voice = s.hear_yourself;
        core.hear_clips = s.hear_clips;
    }

    fn play(&self, audio: Vec<f32>) -> Result<(), String> {
        if self.running.lock().unwrap().is_none() {
            return Err("Turn the voice changer on first".into());
        }
        self.core.lock().unwrap().play(Arc::new(audio));
        Ok(())
    }

    fn play_clip(&self, id: &str) -> Result<(), String> {
        let name = self.settings.lock().unwrap().clips.iter().find(|c| c.id == id).map(|c| c.name.clone())
            .ok_or("That clip is gone")?;
        let bytes = std::fs::read(self.clips_dir().join(format!("{id}.wav"))).map_err(|e| format!("{name}: {e}"))?;
        self.play(clips::decode(&bytes)?)
    }

    fn record(&self, source: &str) -> Result<(), String> {
        if self.recorder.lock().unwrap().is_some() {
            return Ok(());
        }
        self.change(|s| s.record_source = source.to_string())?;
        let s = self.settings.lock().unwrap().clone();
        let new = match source {
            "mic" => pipeline::record(&s.input, false)?,
            _ => pipeline::record(&s.headphones, true)?,
        };
        *self.recorder.lock().unwrap() = Some(new);
        Ok(())
    }

    fn stop_recording(&self) -> Result<(), String> {
        let Some(recorder) = self.recorder.lock().unwrap().take() else { return Ok(()) };
        let audio = recorder.finish();
        if audio.is_empty() {
            return Err("Nothing was heard, so there is no clip".into());
        }
        let id = clips::store(&self.clips_dir(), &clips::encode(&audio)?)?;
        self.change(|s| {
            let name = format!("Recording {}", s.clips.iter().filter(|c| c.name.starts_with("Recording ")).count() + 1);
            s.clips.push(Clip { id, name });
        })
    }

    fn hotkey(&self, action: &str) {
        match action.split_once(':') {
            Some(("preset", name)) => {
                if let Ok(preset) = serde_json::from_value::<Preset>(name.into()) {
                    let Params { gate_db, cleanup, .. } = self.core.lock().unwrap().params();
                    let _ = self.set_params(Params { gate_db, cleanup, ..Params::for_preset(preset) });
                }
            }
            Some(("clip", id)) => { let _ = self.play_clip(id); }
            _ => {
                if action == "record" {
                    let on = self.recorder.lock().unwrap().is_some();
                    let source = self.settings.lock().unwrap().record_source.clone();
                    let _ = if on { self.stop_recording() } else { self.record(&source) };
                    return;
                }
                let mut core = self.core.lock().unwrap();
                match action {
                    "bypass" => core.bypass = !core.bypass,
                    "mute" => core.mute = !core.mute,
                    _ => {}
                }
            }
        }
    }
}

fn changed(app: &AppHandle) {
    let _ = app.emit("state", app.state::<App>().snapshot());
}

fn bind_hotkeys(app: &AppHandle) {
    let state = app.state::<App>();
    let keys = state.settings.lock().unwrap().hotkeys.clone();
    let shortcuts = app.global_shortcut();
    let _ = shortcuts.unregister_all();
    let failed = settings::register_all(&keys, |action, keys| {
        let action = action.to_string();
        shortcuts.on_shortcut(keys, move |app, _, event| {
            if event.state == ShortcutState::Pressed {
                app.state::<App>().hotkey(&action);
                changed(app);
            }
        }).map_err(|e| e.to_string())
    });
    *state.failed.lock().unwrap() = failed;
}

/// Fill in devices that are unset. A missing one is kept, so it comes back when replugged.
fn choose_devices(s: &mut Settings, devices: &pipeline::Devices) {
    let pick = |current: &mut String, all: &[String], wanted: &dyn Fn(&str) -> bool| {
        if current.is_empty() {
            *current = all.iter().find(|d| wanted(d)).cloned().unwrap_or_default();
        }
    };
    pick(&mut s.input, &devices.inputs, &|d| !d.contains("CABLE") && !d.contains("Steam"));
    pick(&mut s.output, &devices.outputs, &|d| d.starts_with("CABLE Input"));
    pick(&mut s.headphones, &devices.outputs, &|d| d.starts_with("Headphones"));
}

#[tauri::command]
fn get_state(app: State<App>) -> Snapshot { app.snapshot() }

#[tauri::command]
fn set_params(app: State<App>, params: Params) -> Result<(), String> { app.set_params(params) }

#[tauri::command]
fn set_devices(handle: AppHandle, app: State<App>, input: String, output: String, headphones: String) -> Result<(), String> {
    app.change(|s| { s.input = input; s.output = output; s.headphones = headphones; })?;
    let on = app.running.lock().unwrap().is_some();
    let result = if on { app.start(&handle) } else { Ok(()) };
    changed(&handle);
    result
}

#[tauri::command]
fn set_hear(handle: AppHandle, app: State<App>, voice: bool, clips: bool) -> Result<(), String> {
    app.change(|s| { s.hear_yourself = voice; s.hear_clips = clips; })?;
    let s = app.settings.lock().unwrap().clone();
    app.set_hear_flags(&s);
    changed(&handle);
    Ok(())
}

#[tauri::command]
fn set_running(handle: AppHandle, app: State<App>, on: bool) -> Result<(), String> {
    let result = if on { app.start(&handle) } else { app.stop(); Ok(()) };
    changed(&handle);
    result
}

#[tauri::command]
fn set_flags(handle: AppHandle, app: State<App>, bypass: bool, mute: bool) {
    { let mut core = app.core.lock().unwrap(); core.bypass = bypass; core.mute = mute; }
    changed(&handle);
}

#[tauri::command]
fn set_hotkey(handle: AppHandle, app: State<App>, action: String, keys: String) -> Result<(), String> {
    app.change(|s| settings::bind(&mut s.hotkeys, &action, &keys))?;
    bind_hotkeys(&handle);
    changed(&handle);
    Ok(())
}

#[tauri::command]
fn pause_hotkeys(handle: AppHandle, paused: bool) {
    if paused {
        let _ = handle.global_shortcut().unregister_all();
    } else {
        bind_hotkeys(&handle);
        changed(&handle);
    }
}

#[tauri::command]
fn add_clip(handle: AppHandle, app: State<App>, path: String) -> Result<(), String> {
    let (id, name) = clips::add(&app.clips_dir(), path.as_ref())?;
    app.change(|s| s.clips.push(Clip { id, name }))?;
    changed(&handle);
    Ok(())
}

#[tauri::command]
fn remove_clip(handle: AppHandle, app: State<App>, id: String) -> Result<(), String> {
    if !app.settings.lock().unwrap().clips.iter().any(|c| c.id == id) {
        return Err("That clip is gone".into());
    }
    app.change(|s| { s.clips.retain(|c| c.id != id); s.hotkeys.remove(&format!("clip:{id}")); })?;
    let _ = std::fs::remove_file(app.clips_dir().join(format!("{id}.wav")));
    let _ = std::fs::remove_file(app.clips_dir().join(format!("{id}.orig.wav")));
    bind_hotkeys(&handle);
    changed(&handle);
    Ok(())
}

#[tauri::command]
fn record(handle: AppHandle, app: State<App>, source: String) -> Result<(), String> {
    let result = app.record(&source);
    changed(&handle);
    result
}

#[tauri::command]
fn stop_recording(handle: AppHandle, app: State<App>) -> Result<(), String> {
    let result = app.stop_recording();
    changed(&handle);
    result
}

#[derive(Serialize)]
struct Wave { seconds: f32, peaks: Vec<f32> }

impl App {
    fn clip_file(&self, id: &str) -> Result<PathBuf, String> {
        if !self.settings.lock().unwrap().clips.iter().any(|c| c.id == id) {
            return Err("That clip is gone".into());
        }
        Ok(self.clips_dir().join(format!("{id}.wav")))
    }
}

/// The shape of a clip, for drawing it.
#[tauri::command]
fn clip_wave(app: State<App>, id: String) -> Result<Wave, String> {
    let audio = clips::decode(&std::fs::read(app.clip_file(&id)?).map_err(|e| e.to_string())?)?;
    let step = audio.len().div_ceil(600).max(1);
    Ok(Wave {
        seconds: audio.len() as f32 / crate::engine::RATE as f32,
        peaks: audio.chunks(step).map(|c| c.iter().fold(0f32, |m, v| m.max(v.abs()))).collect(),
    })
}

/// The WAV itself, so the screen can play it to you alone.
#[tauri::command]
fn clip_bytes(app: State<App>, id: String) -> Result<tauri::ipc::Response, String> {
    let bytes = std::fs::read(app.clip_file(&id)?).map_err(|e| e.to_string())?;
    Ok(tauri::ipc::Response::new(bytes))
}

#[tauri::command]
fn save_clip(app: State<App>, id: String, cuts: Vec<(f32, f32)>) -> Result<(), String> {
    app.clip_file(&id)?;
    clips::edit(&app.clips_dir(), &id, &cuts)
}

#[tauri::command]
fn restore_clip(app: State<App>, id: String) -> Result<(), String> {
    app.clip_file(&id)?;
    clips::restore(&app.clips_dir(), &id)
}

#[tauri::command]
fn play_clip(app: State<App>, id: String) -> Result<(), String> { app.play_clip(&id) }

#[tauri::command]
fn stop_clips(app: State<App>) { app.core.lock().unwrap().stop_clips(); }

#[tauri::command]
async fn studio_health(app: State<'_, App>) -> Result<serde_json::Value, String> {
    let url = app.settings.lock().unwrap().studio_url.clone();
    studio::health(&url).await
}

#[tauri::command]
async fn speak(app: State<'_, App>, voice: String, text: String, language: String, style: String) -> Result<(), String> {
    let url = app.settings.lock().unwrap().studio_url.clone();
    let wav = studio::speak(&url, &voice, &text, &language, &style).await?;
    let audio = clips::decode(&wav)?;
    *app.last_spoken.lock().unwrap() = Some(wav);
    app.play(audio)
}

#[tauri::command]
fn keep_last(handle: AppHandle, app: State<App>, name: String) -> Result<(), String> {
    let wav = app.last_spoken.lock().unwrap().clone().ok_or("Nothing has been spoken yet")?;
    let id = clips::store(&app.clips_dir(), &wav)?;
    app.change(|s| s.clips.push(Clip { id, name }))?;
    changed(&handle);
    Ok(())
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            let mut s = settings::load(&dir.join("settings.json"));
            choose_devices(&mut s, &pipeline::list_devices());
            let levels: Arc<pipeline::Levels> = Default::default();
            app.manage(App {
                core: Arc::new(Mutex::new(Core::new(s.params))),
                levels: levels.clone(),
                settings: Mutex::new(s),
                running: Default::default(),
                failed: Default::default(),
                last_spoken: Default::default(),
                recorder: Default::default(),
                dir,
            });
            bind_hotkeys(app.handle());
            let handle = app.handle().clone();
            std::thread::spawn(move || loop {
                std::thread::sleep(Duration::from_millis(50));
                let (input, output) = levels.take();
                let _ = handle.emit("levels", serde_json::json!({ "input": input, "output": output }));
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![get_state, set_params, set_devices, set_hear, set_running, set_flags, set_hotkey, pause_hotkeys,
            add_clip, remove_clip, clip_wave, clip_bytes, save_clip, restore_clip, record, stop_recording, play_clip, stop_clips, studio_health, speak, keep_last])
        .run(tauri::generate_context!())
        .expect("error while running Mimic");
}
