use crate::engine::{Params, Preset};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::Path};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Clip { pub id: String, pub name: String }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub input: String,
    pub output: String,
    pub headphones: String,
    pub hear_yourself: bool,
    pub hear_clips: bool,
    pub params: Params,
    pub hotkeys: BTreeMap<String, String>,
    pub clips: Vec<Clip>,
    pub studio_url: String,
    /// "headphones" or "mic": what the record button and hotkey capture.
    pub record_source: String,
}

#[derive(Debug, Serialize, Clone)]
pub struct FailedBinding { pub action: String, pub keys: String, pub error: String }

impl Default for Settings {
    fn default() -> Self {
        let mut hotkeys: BTreeMap<String, String> = ["Normal", "Deep", "High", "Robot", "Radio", "Monster"]
            .iter().enumerate()
            .map(|(i, name)| (format!("preset:{name}"), format!("Ctrl+Alt+{}", i + 1)))
            .collect();
        hotkeys.insert("bypass".into(), "Ctrl+Alt+0".into());
        hotkeys.insert("mute".into(), "Ctrl+Alt+M".into());
        hotkeys.insert("record".into(), "Ctrl+Alt+R".into());
        Settings {
            input: String::new(),
            output: String::new(),
            headphones: String::new(),
            hear_yourself: false,
            hear_clips: true,
            params: Params { gate_db: -55.0, cleanup: true, ..Params::for_preset(Preset::Normal) },
            hotkeys,
            clips: Vec::new(),
            studio_url: "http://127.0.0.1:7865".into(),
            record_source: "headphones".into(),
        }
    }
}

pub fn load(path: &Path) -> Settings {
    let parsed = match std::fs::read_to_string(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Settings::default(),
        read => read.ok().and_then(|text| serde_json::from_str(&text).ok()),
    };
    parsed.map(repair).unwrap_or_else(|| {
        // Keep what was there: the next save would otherwise overwrite it.
        let _ = std::fs::copy(path, path.with_extension("bak"));
        Settings::default()
    })
}

/// Undo shortcuts that must never be global, and add ones newer than the saved file.
fn repair(mut s: Settings) -> Settings {
    if !s.hotkeys.contains_key("record") && !s.hotkeys.values().any(|k| k == "Ctrl+Alt+R") {
        s.hotkeys.insert("record".into(), "Ctrl+Alt+R".into());
    }
    s
}

pub fn save(path: &Path, settings: &Settings) -> Result<(), String> {
    let write = || -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        // Write beside it first so a crash never leaves half a file.
        let part = path.with_extension("tmp");
        std::fs::write(&part, serde_json::to_string_pretty(settings)?)?;
        std::fs::rename(part, path)
    };
    write().map_err(|e| format!("Couldn't save settings: {e}"))
}

/// One combination drives one action: whoever had it before loses it.
pub fn bind(keys: &mut BTreeMap<String, String>, action: &str, combo: &str) {
    if !combo.is_empty() {
        for other in keys.values_mut().filter(|k| *k == combo) {
            other.clear();
        }
    }
    keys.insert(action.to_string(), combo.to_string());
}

pub fn register_all(keys: &BTreeMap<String, String>, mut register: impl FnMut(&str, &str) -> Result<(), String>) -> Vec<FailedBinding> {
    keys.iter()
        .filter(|(_, k)| !k.is_empty())
        .filter_map(|(action, k)| {
            register(action, k).err().map(|error| FailedBinding { action: action.clone(), keys: k.clone(), error })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("mimic-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir.join("settings.json")
    }
    #[test]
    fn what_is_saved_comes_back() {
        let path = temp("roundtrip");
        let mut s = Settings { input: "Mic".into(), hear_yourself: true, ..Default::default() };
        s.clips.push(Clip { id: "a".into(), name: "Horn".into() });
        save(&path, &s).unwrap();
        assert_eq!(load(&path), s);
    }
    #[test]
    fn a_corrupt_file_gives_defaults_and_is_kept() {
        let path = temp("corrupt");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "{ nope").unwrap();
        assert_eq!(load(&path), Settings::default());
        assert_eq!(std::fs::read_to_string(path.with_extension("bak")).unwrap(), "{ nope");
    }
    #[test]
    fn defaults_bind_each_preset_bypass_and_mute() {
        let keys = Settings::default().hotkeys;
        assert_eq!(keys["preset:Normal"], "Ctrl+Alt+1");
        assert_eq!(keys["preset:Monster"], "Ctrl+Alt+6");
        assert_eq!(keys["bypass"], "Ctrl+Alt+0");
        assert_eq!(keys["mute"], "Ctrl+Alt+M");
    }
    #[test]
    fn a_taken_hotkey_is_reported_and_the_rest_still_register() {
        let keys = BTreeMap::from([("bypass".to_string(), "Ctrl+Alt+0".to_string()), ("mute".to_string(), "Ctrl+Alt+M".to_string())]);
        let mut done = Vec::new();
        let failed = register_all(&keys, |action, _| if action == "bypass" { Err("taken".into()) } else { done.push(action.to_string()); Ok(()) });
        assert_eq!(failed.len(), 1);
        assert_eq!(failed[0].action, "bypass");
        assert_eq!(done, ["mute"]);
    }
    #[test]
    fn a_hotkey_moves_to_the_newest_action() {
        let mut keys = BTreeMap::from([("mute".to_string(), "Ctrl+Alt+M".to_string())]);
        bind(&mut keys, "bypass", "Ctrl+Alt+M");
        assert_eq!(keys["bypass"], "Ctrl+Alt+M");
        assert_eq!(keys["mute"], "");
    }
    #[test]
    fn an_unreadable_file_is_kept_too() {
        let path = temp("binary");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, [0xff, 0xfe, 0x00]).unwrap();
        assert_eq!(load(&path), Settings::default());
        assert!(path.with_extension("bak").exists());
    }
    #[test]
    fn a_single_key_shortcut_is_kept() {
        let path = temp("single");
        let mut s = Settings::default();
        s.hotkeys.insert("clip:a".into(), "Q".into());
        save(&path, &s).unwrap();
        assert_eq!(load(&path).hotkeys["clip:a"], "Q");
    }
}
