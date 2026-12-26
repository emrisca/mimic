import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { ask, open } from "@tauri-apps/plugin-dialog";

export const PRESETS = ["Normal", "Deep", "High", "Robot", "Radio", "Monster"] as const;
export type Preset = (typeof PRESETS)[number];
const SEMITONES: Record<Preset, number> = { Normal: 0, Deep: -5, High: 5, Robot: 0, Radio: 0, Monster: -7 };
export type Params = { preset: Preset; semitones: number; strength: number; gate_db: number; cleanup: boolean };
export const paramsFor = (preset: Preset, gate_db: number, cleanup: boolean): Params =>
  ({ preset, semitones: SEMITONES[preset], strength: 1, gate_db, cleanup });

export type Snapshot = {
  settings: {
    input: string; output: string; headphones: string; hear_yourself: boolean; hear_clips: boolean; params: Params;
    record_source?: string; hotkeys: Record<string, string>; clips: { id: string; name: string }[];
  };
  devices: { inputs: string[]; outputs: string[] };
  running: boolean; bypass: boolean; mute: boolean; recording: boolean;
  failed_hotkeys: { action: string; keys: string; error: string }[];
};
export type Studio = {
  voices: { id: string; name: string }[];
  my_voices: { id: string; name: string }[];
  languages: string[];
};

let player: AudioContext | null = null;

/** Play parts of a clip through this PC's default output only. Nobody else hears it. */
async function preview(id: string, parts: [number, number][]) {
  await player?.close();
  player = new AudioContext();
  const sound = await player.decodeAudioData(await invoke<ArrayBuffer>("clip_bytes", { id }));
  let at = player.currentTime;
  for (const [from, to] of parts) {
    const source = player.createBufferSource();
    source.buffer = sound;
    source.connect(player.destination);
    source.start(at, from, to - from);
    at += to - from;
  }
}

export const api = {
  preview,
  clipWave: (id: string) => invoke<{ seconds: number; peaks: number[] }>("clip_wave", { id }),
  saveClip: (id: string, cuts: [number, number][]) => invoke<void>("save_clip", { id, cuts }),
  restoreClip: (id: string) => invoke<void>("restore_clip", { id }),
  minimize: () => getCurrentWindow().minimize(),
  toggleMaximize: () => getCurrentWindow().toggleMaximize(),
  close: () => getCurrentWindow().close(),
  getState: () => invoke<Snapshot>("get_state"),
  setParams: (params: Params) => invoke<void>("set_params", { params }),
  setDevices: (input: string, output: string, headphones: string) =>
    invoke<void>("set_devices", { input, output, headphones }),
  setHear: (voice: boolean, clips: boolean) => invoke<void>("set_hear", { voice, clips }),
  setRunning: (on: boolean) => invoke<void>("set_running", { on }),
  setFlags: (bypass: boolean, mute: boolean) => invoke<void>("set_flags", { bypass, mute }),
  setHotkey: (action: string, keys: string) => invoke<void>("set_hotkey", { action, keys }),
  pauseHotkeys: (paused: boolean) => invoke<void>("pause_hotkeys", { paused }),
  pickClip: async () => {
    const path = await open({ filters: [{ name: "Sound", extensions: ["wav"] }] });
    if (path) await invoke("add_clip", { path });
  },
  confirm: (question: string) => ask(question, { title: "Mimic", kind: "warning" }),
  record: (source: string) => invoke<void>("record", { source }),
  stopRecording: () => invoke<void>("stop_recording"),
  removeClip: (id: string) => invoke<void>("remove_clip", { id }),
  playClip: (id: string) => invoke<void>("play_clip", { id }),
  stopClips: () => invoke<void>("stop_clips"),
  studioHealth: () => invoke<Studio>("studio_health"),
  speak: (voice: string, text: string, language: string, style: string) => invoke<void>("speak", { voice, text, language, style }),
  keepLast: (name: string) => invoke<void>("keep_last", { name }),
  on: <T>(event: "state" | "levels" | "engine_error", handler: (payload: T) => void) =>
    listen<T>(event, (e) => handler(e.payload)),
};
