// @vitest-environment jsdom
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";

const handlers: Record<string, (p: unknown) => void> = {};
vi.mock("./api", async (original) => {
  const real = await original<typeof import("./api")>();
  const fn = () => vi.fn().mockResolvedValue(undefined);
  return {
    ...real,
    api: {
      getState: vi.fn(), setParams: fn(), setDevices: fn(), setRunning: fn(), setFlags: fn(), setHotkey: fn(),
      pickClip: fn(), clipWave: vi.fn(), saveClip: fn(), restoreClip: fn(), preview: fn(), setHear: fn(), pauseHotkeys: fn(), minimize: fn(), toggleMaximize: fn(), close: fn(), record: fn(), stopRecording: fn(), confirm: vi.fn(), removeClip: fn(), playClip: fn(), stopClips: fn(), studioHealth: vi.fn(), speak: fn(), keepLast: fn(),
      on: vi.fn((name: string, h: (p: unknown) => void) => { handlers[name] = h; return Promise.resolve(() => {}); }),
    },
  };
});
import App, { keysFrom } from "./App";
import { api, type Snapshot } from "./api";

const state: Snapshot = {
  settings: {
    input: "Mic", output: "CABLE Input", headphones: "Headphones", hear_yourself: false, hear_clips: true,
    params: { preset: "Normal", semitones: 0, strength: 1, gate_db: -55, cleanup: true },
    hotkeys: { "preset:Deep": "Ctrl+Alt+2" }, clips: [{ id: "a", name: "Air horn" }],
  },
  devices: { inputs: ["Mic"], outputs: ["CABLE Input", "Headphones"] },
  running: false, bypass: false, mute: false, recording: false,
  failed_hotkeys: [{ action: "preset:Deep", keys: "Ctrl+Alt+2", error: "taken" }],
};
beforeEach(() => { vi.mocked(api.getState).mockResolvedValue(state); });
afterEach(cleanup);

test("picking Deep lowers the voice and keeps the noise gate", async () => {
  render(<App />);
  fireEvent.click(await screen.findByRole("button", { name: /^Deep/ }));
  expect(api.setParams).toHaveBeenCalledWith({ preset: "Deep", semitones: -5, strength: 1, gate_db: -55, cleanup: true });
  for (const name of ["Normal", "High", "Robot", "Radio", "Monster"]) screen.getByRole("button", { name: new RegExp(`^${name}`) });
});
test("an engine error is shown", async () => {
  render(<App />);
  await screen.findByRole("button", { name: /^Deep/ });
  act(() => handlers.engine_error('"Mic" stopped working'));
  expect(screen.getByRole("alert").textContent).toContain("stopped working");
});
test("a clip plays from the soundboard", async () => {
  render(<App />);
  fireEvent.click(await screen.findByRole("button", { name: "Soundboard" }));
  fireEvent.click(screen.getByRole("button", { name: "Play Air horn" }));
  expect(api.playClip).toHaveBeenCalledWith("a");
});
test("typed lines say why when the studio is off", async () => {
  vi.mocked(api.studioHealth).mockRejectedValue("Voice studio is off");
  render(<App />);
  fireEvent.click(await screen.findByRole("button", { name: "Type to talk" }));
  expect((await screen.findByRole("alert")).textContent).toContain("Voice studio is off");
});
test("a taken hotkey is flagged", async () => {
  render(<App />);
  fireEvent.click(await screen.findByRole("button", { name: "Settings" }));
  screen.getByText(/already used/i);
});
test("key presses become hotkey names", () => {
  const press = { ctrlKey: true, altKey: true, shiftKey: false, metaKey: false };
  expect(keysFrom({ ...press, code: "KeyM" })).toBe("Ctrl+Alt+M");
  expect(keysFrom({ ...press, code: "Digit3" })).toBe("Ctrl+Alt+3");
  expect(keysFrom({ ...press, code: "ControlLeft" })).toBeNull();
});
test("declining the question keeps the clip", async () => {
  vi.mocked(api.confirm).mockResolvedValue(false);
  render(<App />);
  fireEvent.click(await screen.findByRole("button", { name: "Soundboard" }));
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Remove Air horn" })); });
  expect(api.confirm).toHaveBeenCalled();
  expect(api.removeClip).not.toHaveBeenCalled();
});
test("a slider shows its new value straight away", async () => {
  render(<App />);
  const pitch = (await screen.findByRole("slider", { name: /Pitch/ })) as HTMLInputElement;
  fireEvent.change(pitch, { target: { value: "3" } });
  expect(pitch.value).toBe("3");
});
test("records what you hear, or your mic", async () => {
  render(<App />);
  fireEvent.click(await screen.findByRole("button", { name: "Soundboard" }));
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Record" })); });
  expect(api.record).toHaveBeenCalledWith("headphones");
  fireEvent.change(screen.getByRole("combobox", { name: /Record from/ }), { target: { value: "mic" } });
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Record" })); });
  expect(api.record).toHaveBeenCalledWith("mic");
});
test("a running recording can be stopped", async () => {
  vi.mocked(api.getState).mockResolvedValue({ ...state, recording: true });
  render(<App />);
  fireEvent.click(await screen.findByRole("button", { name: "Soundboard" }));
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Stop recording" })); });
  expect(api.stopRecording).toHaveBeenCalled();
});
test("the app has its own window buttons and drag area", async () => {
  const { container } = render(<App />);
  fireEvent.click(await screen.findByRole("button", { name: "Minimize" }));
  fireEvent.click(screen.getByRole("button", { name: "Maximize" }));
  fireEvent.click(screen.getByRole("button", { name: "Close" }));
  expect(api.minimize).toHaveBeenCalled();
  expect(api.toggleMaximize).toHaveBeenCalled();
  expect(api.close).toHaveBeenCalled();
  expect(container.querySelector("[data-tauri-drag-region]")).not.toBeNull();
});
test("any single key can be a shortcut", () => {
  const press = { ctrlKey: false, altKey: false, shiftKey: false, metaKey: false };
  expect(keysFrom({ ...press, code: "KeyF" })).toBe("F");
  expect(keysFrom({ ...press, code: "Digit1" })).toBe("1");
  expect(keysFrom({ ...press, code: "Numpad4" })).toBe("Numpad4");
  expect(keysFrom({ ...press, code: "BracketLeft" })).toBe("BracketLeft");
  expect(keysFrom({ ...press, code: "Space" })).toBe("Space");
  expect(keysFrom({ ...press, code: "ShiftLeft" })).toBeNull();
});
test("Escape leaves a shortcut as it was", async () => {
  render(<App />);
  fireEvent.click(await screen.findByRole("button", { name: "Soundboard" }));
  fireEvent.keyDown(screen.getByRole("textbox", { name: "Hotkey for clip:a" }), { key: "Escape", code: "Escape" });
  expect(api.setHotkey).not.toHaveBeenCalled();
});
test("shortcuts are paused while a box is listening, so used ones can be typed", async () => {
  render(<App />);
  fireEvent.click(await screen.findByRole("button", { name: "Soundboard" }));
  const box = screen.getByRole("textbox", { name: "Hotkey for clip:a" });
  fireEvent.focus(box);
  expect(api.pauseHotkeys).toHaveBeenLastCalledWith(true);
  fireEvent.blur(box);
  expect(api.pauseHotkeys).toHaveBeenLastCalledWith(false);
});
test("hearing my voice and the soundboard are separate switches", async () => {
  render(<App />);
  const voice = await screen.findByRole("checkbox", { name: "Hear my voice" });
  await act(async () => { fireEvent.click(voice); });
  expect(api.setHear).toHaveBeenLastCalledWith(true, true);
  await act(async () => { fireEvent.click(screen.getByRole("checkbox", { name: "Hear soundboard" })); });
  expect(api.setHear).toHaveBeenLastCalledWith(false, false);
  expect(api.setHear).toHaveBeenCalledTimes(2);
});
test("parts of a recording can be cut out, previewed and saved", async () => {
  vi.mocked(api.clipWave).mockResolvedValue({ seconds: 10, peaks: [0.1, 0.5, 0.2] });
  render(<App />);
  fireEvent.click(await screen.findByRole("button", { name: "Soundboard" }));
  fireEvent.click(screen.getByRole("button", { name: "Edit Air horn" }));
  const from = await screen.findByRole("spinbutton", { name: "From" });
  const to = screen.getByRole("spinbutton", { name: "To" });
  const cut = (a: string, b: string) => {
    fireEvent.change(from, { target: { value: a } });
    fireEvent.change(to, { target: { value: b } });
    fireEvent.click(screen.getByRole("button", { name: "Cut out selection" }));
  };
  cut("2", "4");
  cut("7", "8");
  screen.getByText(/7\.0 s left/);
  fireEvent.click(screen.getByRole("button", { name: "Undo" }));
  screen.getByText(/8\.0 s left/);
  fireEvent.click(screen.getByRole("button", { name: "Play result" }));
  expect(api.preview).toHaveBeenCalledWith("a", [[0, 2], [4, 10]]);
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Save" })); });
  expect(api.saveClip).toHaveBeenCalledWith("a", [[2, 4]]);
});

test("the status window says what is in use", async () => {
  render(<App />);
  const status = await screen.findByRole("region", { name: "Status" });
  for (const text of ["mic Mic", "out CABLE Input", "voice Normal", "changer off"]) expect(status.textContent).toContain(text);
});

test("a heading still reads properly when animation frames are paused", async () => {
  vi.stubGlobal("matchMedia", () => ({ matches: false }));
  let ran = false; // one frame plays, then the page is paused
  vi.stubGlobal("requestAnimationFrame", (frame: (now: number) => void) => { if (!ran) { ran = true; setTimeout(() => frame(performance.now())); } return 1; });
  try {
    render(<App />);
    const heading = await screen.findByRole("heading", { level: 2 });
    await act(() => new Promise((done) => setTimeout(done, 800)));
    expect(heading.querySelector("[aria-hidden]")!.textContent).toBe("Voice");
  } finally { vi.unstubAllGlobals(); }
});
