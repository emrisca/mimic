import { useEffect, useRef, useState } from "react";
import { api, paramsFor, PRESETS, type Snapshot, type Studio } from "./api";
import { Cava, Head, Meter, Scramble, useLevels, useRipple } from "./fx";
import logo from "./assets/head.png";
import iconVoice from "./assets/icon-voice.png";
import iconBoard from "./assets/icon-board.png";
import iconTalk from "./assets/icon-talk.png";
import iconGear from "./assets/icon-gear.png";
import "./theme.css";

type Keys = { ctrlKey: boolean; altKey: boolean; shiftKey: boolean; metaKey: boolean; code: string };

/** "Ctrl+Alt+M" or just "Q" for a key press; null while only modifiers are down. */
export function keysFrom(e: Keys): string | null {
  if (!e.code || /^(Control|Alt|Shift|Meta|OS)/.test(e.code)) return null;
  const key = /^(Key|Digit)(.)$/.exec(e.code)?.[2] ?? e.code;
  const mods = [e.ctrlKey && "Ctrl", e.altKey && "Alt", e.shiftKey && "Shift", e.metaKey && "Super"].filter(Boolean);
  return [...mods, key].join("+");
}

const PAGES = ["Voice", "Soundboard", "Type to talk", "Settings"] as const;
const ICONS = [iconVoice, iconBoard, iconTalk, iconGear];
const BLURB: Record<string, string> = {
  Normal: "Your own voice", Deep: "Lower and heavier", High: "Lighter and higher",
  Robot: "Metallic buzz", Radio: "Old walkie-talkie", Monster: "Low and gritty",
};
type Run = (action: Promise<unknown>) => Promise<void>;

export default function App() {
  const [state, setState] = useState<Snapshot | null>(null);
  const [page, setPage] = useState<(typeof PAGES)[number]>("Voice");
  const [error, setError] = useState("");
  const refresh = () => api.getState().then(setState).catch((e) => setError(String(e)));
  const run: Run = (action) => action.then(() => { setError(""); }, (e) => setError(String(e))).then(refresh);

  useRipple();
  useEffect(() => {
    refresh();
    const stops = [api.on<Snapshot>("state", setState), api.on<string>("engine_error", setError)];
    return () => stops.forEach((stop) => stop.then((off) => off()));
  }, []);

  if (!state) return <main className="content">{error && <p role="alert">{error}</p>}</main>;
  return (
    <div className="shell">
      <nav aria-label="Pages">
        <h1 data-tauri-drag-region><img src={logo} alt="" />Mimic</h1>
        {PAGES.map((name, i) => (
          <button key={name} className={name === page ? "nav active" : "nav"} onClick={() => setPage(name)}><img src={ICONS[i]} alt="" />{name}</button>
        ))}
        <div className="spacer" />
        <Cava />
        <Meters />
        <button className={state.running ? "power on" : "power"} onClick={() => run(api.setRunning(!state.running))}>
          {state.running ? "Turn off" : "Turn on"}
        </button>
        <label><input type="checkbox" checked={state.bypass} onChange={() => run(api.setFlags(!state.bypass, state.mute))} /> Bypass</label>
        <label><input type="checkbox" checked={state.mute} onChange={() => run(api.setFlags(state.bypass, !state.mute))} /> Mute mic</label>
        <label><input type="checkbox" checked={state.settings.hear_yourself} onChange={() => run(api.setHear(!state.settings.hear_yourself, state.settings.hear_clips))} /> Hear my voice</label>
        <label><input type="checkbox" checked={state.settings.hear_clips} onChange={() => run(api.setHear(state.settings.hear_yourself, !state.settings.hear_clips))} /> Hear soundboard</label>
      </nav>
      <div className="pane">
      <header className="titlebar" data-tauri-drag-region>
        <div className="bar" data-tauri-drag-region>
          <button aria-label="Minimize" onClick={() => api.minimize()}><svg viewBox="0 0 10 10"><path d="M0 5h10" /></svg></button>
          <button aria-label="Maximize" onClick={() => api.toggleMaximize()}><svg viewBox="0 0 10 10"><path d="M.5.5h9v9h-9z" /></svg></button>
          <button aria-label="Close" className="close" onClick={() => api.close()}><svg viewBox="0 0 10 10"><path d="M0 0l10 10M10 0L0 10" /></svg></button>
        </div>
      </header>
      <main className="content">
        {error && <p role="alert">{error}</p>}
        {page === "Voice" && <Voice state={state} run={run} />}
        {page === "Soundboard" && <Soundboard state={state} run={run} />}
        {page === "Type to talk" && <TypeToTalk run={run} />}
        {page === "Settings" && <SettingsPage state={state} run={run} />}
      </main>
      </div>
    </div>
  );
}

function Meters() {
  const levels = useLevels();
  return (
    <div className="meters">
      <Meter label="Mic" level={levels.input} />
      <Meter label="Out" level={levels.output} />
    </div>
  );
}

function Status({ state }: { state: Snapshot }) {
  const s = state.settings;
  const rows = [["mic", s.input || "not chosen"], ["out", s.output || "not chosen"], ["voice", s.params.preset],
    ["changer", state.running ? "on" : "off"], ["clips", String(s.clips.length)]];
  return (
    <div className="hero">
      <div className="win fetch" role="region" aria-label="Status">
        <div>
          <div><b>mimic@voice</b></div>
          {rows.map(([name, value]) => <div key={name} title={value}><b>{name}</b> {value}</div>)}
        </div>
      </div>
      <Head />
    </div>
  );
}

function Voice({ state, run }: { state: Snapshot; run: Run }) {
  const p = state.settings.params;
  // The sliders keep their own copy so dragging never waits for the engine.
  const [draft, setDraft] = useState(p);
  useEffect(() => setDraft(p), [p.preset, p.semitones, p.strength, p.gate_db, p.cleanup]);
  const set = (change: Partial<typeof p>) => {
    const next = { ...draft, ...change };
    setDraft(next);
    api.setParams(next).catch((e) => run(Promise.reject(e)));
  };
  return (
    <>
      <h2><Scramble text="Voice" /></h2>
      <Status state={state} />
      <div className="grid">
        {PRESETS.map((preset) => (
          <button key={preset} className={preset === p.preset ? "card active" : "card"} aria-pressed={preset === p.preset}
            onClick={() => run(api.setParams(paramsFor(preset, p.gate_db, p.cleanup)))}>
            <strong>{preset}</strong>
            <span>{BLURB[preset]}</span>
            <kbd>{state.settings.hotkeys[`preset:${preset}`]}</kbd>
          </button>
        ))}
      </div>
      <section className="win">
        <label><input type="checkbox" checked={draft.cleanup} onChange={() => set({ cleanup: !draft.cleanup })} /> Mic clean-up (from Spud)</label>
        <label>Pitch <input type="range" min={-12} max={12} step={1} value={draft.semitones} onChange={(e) => set({ semitones: +e.target.value })} /> <output>{draft.semitones}</output></label>
        <label>Effect strength <input type="range" min={0} max={1} step={0.05} value={draft.strength} onChange={(e) => set({ strength: +e.target.value })} /> <output>{Math.round(draft.strength * 100)}%</output></label>
        <label>Noise gate <input type="range" min={-100} max={-20} step={1} value={draft.gate_db} onChange={(e) => set({ gate_db: +e.target.value })} /> <output>{draft.gate_db <= -100 ? "Off" : `${draft.gate_db} dB`}</output></label>
      </section>
    </>
  );
}

function Soundboard({ state, run }: { state: Snapshot; run: Run }) {
  const [editing, setEditing] = useState<{ id: string; name: string } | null>(null);
  const [source, setSource] = useState(state.settings.record_source ?? "headphones");
  return (
    <>
      <h2><Scramble text="Soundboard" /></h2>
      <div className="win">
      <div className="row">
        <label>Record from <select value={source} disabled={state.recording} onChange={(e) => setSource(e.target.value)}>
          <option value="headphones">What I hear (headphones)</option>
          <option value="mic">My mic</option>
        </select></label>
        {state.recording
          ? <button className="primary" onClick={() => run(api.stopRecording())}>Stop recording</button>
          : <button className="primary" onClick={() => run(api.record(source))}>Record</button>}
        <Hotkey action="record" state={state} run={run} />
      </div>
      <p className="quiet">{state.recording ? "Recording… up to 2 minutes." : "Let people know before you record them."}</p>
      <p className="quiet">A single key works as a shortcut, but while Mimic is open that key will not type anywhere else.</p>
      <div className="row">
        <button onClick={() => run(api.pickClip())}>Add a WAV file</button>
        <button onClick={() => run(api.stopClips())}>Stop all</button>
      </div>
      </div>
      {!state.settings.clips.length && <p className="win quiet">No clips yet. Add a file, or keep a typed line.</p>}
      {editing && <ClipEditor key={editing.id} clip={editing} run={run} close={() => setEditing(null)} />}
      <div className="grid">
        {state.settings.clips.map((clip) => (
          <div key={clip.id} className="card">
            <strong>{clip.name}</strong>
            <Hotkey action={`clip:${clip.id}`} state={state} run={run} />
            <div className="row">
              <button aria-label={`Play ${clip.name}`} onClick={() => run(api.playClip(clip.id))}>Play</button>
              <button aria-label={`Edit ${clip.name}`} onClick={() => setEditing(clip)}>Edit</button>
              <button aria-label={`Remove ${clip.name}`} onClick={async () => { if (await api.confirm(`Remove "${clip.name}"?`)) run(api.removeClip(clip.id)); }}>Remove</button>
            </div>
          </div>
        ))}
      </div>
    </>
  );
}

/** The stretches of 0..seconds that survive the cuts. */
function kept(seconds: number, cuts: [number, number][]): [number, number][] {
  const out: [number, number][] = [];
  let from = 0;
  for (const [a, b] of [...cuts].sort((x, y) => x[0] - y[0])) {
    if (a > from) out.push([from, a]);
    from = Math.max(from, b);
  }
  if (seconds > from) out.push([from, seconds]);
  return out;
}

function ClipEditor({ clip, run, close }: { clip: { id: string; name: string }; run: Run; close: () => void }) {
  const [wave, setWave] = useState<{ seconds: number; peaks: number[] } | null>(null);
  const [cuts, setCuts] = useState<[number, number][]>([]);
  const [from, setFrom] = useState(0);
  const [to, setTo] = useState(0);
  const dragging = useRef<number | null>(null);
  const load = () => run(api.clipWave(clip.id).then((w) => { setWave(w); setCuts([]); setFrom(0); setTo(0); }));
  useEffect(() => { load(); }, []);
  if (!wave) return null;

  const { seconds, peaks } = wave;
  const parts = kept(seconds, cuts);
  const left = parts.reduce((sum, [a, b]) => sum + b - a, 0);
  const [start, end] = [Math.min(from, to), Math.min(Math.max(from, to), seconds)];
  const at = (e: React.PointerEvent<SVGSVGElement>) => {
    const box = e.currentTarget.getBoundingClientRect();
    return Math.round(Math.min(1, Math.max(0, (e.clientX - box.left) / box.width)) * seconds * 100) / 100;
  };
  const x = (t: number) => (t / seconds) * peaks.length;
  return (
    <div className="card editor">
      <strong>Editing {clip.name}</strong>
      <span>Drag across the sound to select a part, or type the seconds.</span>
      <svg role="img" aria-label="Waveform" viewBox={`0 0 ${peaks.length} 100`} preserveAspectRatio="none"
        onPointerDown={(e) => { e.currentTarget.setPointerCapture(e.pointerId); dragging.current = at(e); setFrom(at(e)); setTo(at(e)); }}
        onPointerMove={(e) => { if (dragging.current !== null) setTo(at(e)); }}
        onPointerUp={() => { dragging.current = null; }}>
        {cuts.map(([a, b], i) => <rect key={i} className="cut" x={x(a)} width={x(b) - x(a)} y={0} height={100} />)}
        <rect className="pick" x={x(start)} width={Math.max(0, x(end) - x(start))} y={0} height={100} />
        {peaks.map((p, i) => <path key={i} d={`M${i + 0.5} ${50 - Math.max(1, p * 48)}V${50 + Math.max(1, p * 48)}`} />)}
      </svg>
      <div className="row">
        <label>From <input type="number" min={0} max={seconds} step={0.1} value={from} onChange={(e) => setFrom(+e.target.value)} /></label>
        <label>To <input type="number" min={0} max={seconds} step={0.1} value={to} onChange={(e) => setTo(+e.target.value)} /></label>
        <button disabled={end <= start} onClick={() => { setCuts([...cuts, [start, end]]); setFrom(0); setTo(0); }}>Cut out selection</button>
        <button disabled={end <= start} onClick={() => api.preview(clip.id, [[start, end]])}>Play selection</button>
        <button disabled={!cuts.length} onClick={() => setCuts(cuts.slice(0, -1))}>Undo</button>
      </div>
      <div className="row">
        <span>{left.toFixed(1)} s left</span>
        <button onClick={() => api.preview(clip.id, parts)}>Play result</button>
        <button className="primary" disabled={!cuts.length || left <= 0} onClick={() => run(api.saveClip(clip.id, cuts).then(close))}>Save</button>
        <button onClick={() => run(api.restoreClip(clip.id).then(load))}>Restore original</button>
        <button onClick={close}>Close</button>
      </div>
    </div>
  );
}

function TypeToTalk({ run }: { run: Run }) {
  const [studio, setStudio] = useState<Studio | null>(null);
  const [problem, setProblem] = useState("");
  const [form, setForm] = useState({ voice: "ryan", text: "", language: "Auto", style: "" });
  const [busy, setBusy] = useState(false);
  const spoken = useRef("");
  const [canKeep, setCanKeep] = useState(false);
  const check = () => api.studioHealth().then((s) => { setStudio(s); setProblem(""); }, (e) => setProblem(String(e)));
  useEffect(() => { check(); }, []);

  async function speak() {
    setBusy(true);
    setCanKeep(false);
    await run(api.speak(form.voice, form.text, form.language, form.style).then(() => {
      spoken.current = form.text.slice(0, 40);
      setCanKeep(true);
    }));
    setBusy(false);
  }
  const field = (name: keyof typeof form) => ({
    value: form[name],
    onChange: (e: { target: { value: string } }) => setForm({ ...form, [name]: e.target.value }),
  });

  return (
    <>
      <h2><Scramble text="Type to talk" /></h2>
      {problem && <p role="alert">{problem} <button onClick={check}>Try again</button></p>}
      <div className="win">
      <textarea aria-label="Line to speak" maxLength={5000} rows={5} placeholder="Type what you want said…" {...field("text")} />
      <div className="row">
        <label>Voice <select {...field("voice")}>
          {[...(studio?.my_voices ?? []), ...(studio?.voices ?? [])].map((v) => <option key={v.id} value={v.id}>{v.name}</option>)}
        </select></label>
        <label>Language <select {...field("language")}>
          {(studio?.languages ?? ["Auto"]).map((l) => <option key={l}>{l}</option>)}
        </select></label>
        <label>How to say it <input placeholder="calm, excited…" {...field("style")} /></label>
      </div>
      <div className="row">
        <button className="primary" disabled={busy || !studio || !form.text.trim()} onClick={speak}>{busy ? "Making it…" : "Say it"}</button>
        {canKeep && <button onClick={() => run(api.keepLast(spoken.current)).then(() => setCanKeep(false))}>Keep on soundboard</button>}
      </div>
      </div>
    </>
  );
}

function Hotkey({ action, state, run }: { action: string; state: Snapshot; run: Run }) {
  const failed = state.failed_hotkeys.find((f) => f.action === action);
  const [refused, setRefused] = useState(false);
  return (
    <span className="hotkey">
      <input readOnly aria-label={`Hotkey for ${action}`} placeholder="No hotkey" title="Click, then press the keys" value={state.settings.hotkeys[action] ?? ""}
        // Shortcuts already in use never reach the page, so switch them off while this box listens.
        onFocus={() => { api.pauseHotkeys(true); }}
        onBlur={() => { setRefused(false); api.pauseHotkeys(false); }}
        onKeyDown={(e) => {
          if (e.key === "Tab" || ["Control", "Alt", "Shift", "Meta"].includes(e.key)) return;
          e.preventDefault();
          if (e.key === "Escape") return e.currentTarget.blur();
          const keys = e.key === "Backspace" ? "" : keysFrom(e.nativeEvent);
          setRefused(keys === null);
          if (keys !== null) {
            run(api.setHotkey(action, keys));
            e.currentTarget.blur();
          }
        }} />
      {refused && <em>That key cannot be a shortcut</em>}
      {failed && <em>Already used by another program</em>}
    </span>
  );
}

function SettingsPage({ state, run }: { state: Snapshot; run: Run }) {
  const s = state.settings;
  const set = (change: Partial<typeof s>) => {
    const next = { ...s, ...change };
    run(api.setDevices(next.input, next.output, next.headphones));
  };
  const device = (label: string, key: "input" | "output" | "headphones", all: string[]) => (
    <label>{label} <select value={s[key]} onChange={(e) => set({ [key]: e.target.value })}>
      {!all.includes(s[key]) && <option value={s[key]}>{s[key] ? `${s[key]} (not found)` : "Choose…"}</option>}
      {all.map((name) => <option key={name}>{name}</option>)}
    </select></label>
  );
  return (
    <>
      <h2><Scramble text="Settings" /></h2>
      <section className="win">
        {device("Microphone", "input", state.devices.inputs)}
        {device("Send voice to", "output", state.devices.outputs)}
        {device("Headphones", "headphones", state.devices.outputs)}
        <p className="quiet">In Discord and games, choose <b>CABLE Output</b> as the microphone.</p>
      </section>
      <div className="win">
      <h3>Hotkeys</h3>
      <p className="quiet">Click a box and press the keys. Backspace clears it.</p>
      <section className="hotkeys">
        {[...PRESETS.map((p) => `preset:${p}`), "bypass", "mute", "record"].map((action) => (
          <label key={action}>{action.replace("preset:", "")} <Hotkey action={action} state={state} run={run} /></label>
        ))}
      </section>
      </div>
    </>
  );
}
