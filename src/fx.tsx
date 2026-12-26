// Black-and-white pixel decoration (Skull motion components plus our own pixel pieces).
// Everything here is for looks: it holds no app state.
import { useEffect, useState } from "react";
import { api } from "./api";
import head from "./assets/head.png";

const still = () => window.matchMedia?.("(prefers-reduced-motion: reduce)").matches ?? true;

export function useLevels() {
  const [levels, setLevels] = useState({ input: 0, output: 0 });
  useEffect(() => {
    const stop = api.on<{ input: number; output: number }>("levels", setLevels);
    return () => { stop.then((off) => off()); };
  }, []);
  return levels;
}

/** motion-text-scramble: the text decodes from random characters when it appears. */
export function Scramble({ text }: { text: string }) {
  const [shown, setShown] = useState(text);
  useEffect(() => {
    setShown(text);
    if (still()) return;
    const noise = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789#$%&?";
    const start = performance.now();
    let frame = requestAnimationFrame(function tick(now) {
      const done = Math.min(1, (now - start) / 500);
      setShown([...text].map((c, i) => (c === " " || i < done * text.length ? c : noise[Math.floor(Math.random() * noise.length)])).join(""));
      if (done < 1) frame = requestAnimationFrame(tick);
    });
    // A hidden or paused page stops giving frames; the real words must still land.
    const settle = setTimeout(() => setShown(text), 700);
    return () => { cancelAnimationFrame(frame); clearTimeout(settle); };
  }, [text]);
  return <><span className="sr">{text}</span><span aria-hidden="true">{shown}</span></>;
}

/** motion-ripple-click: a ripple from the click point on every button. */
export function useRipple() {
  useEffect(() => {
    const onClick = (e: MouseEvent) => {
      const button = (e.target as Element).closest?.("button");
      if (!button || button.disabled || still()) return;
      const box = button.getBoundingClientRect();
      const x = e.detail ? e.clientX - box.left : box.width / 2;
      const y = e.detail ? e.clientY - box.top : box.height / 2;
      const size = 2 * Math.hypot(Math.max(x, box.width - x), Math.max(y, box.height - y));
      const ink = document.createElement("i");
      ink.className = "ripple";
      ink.setAttribute("aria-hidden", "true");
      Object.assign(ink.style, { left: `${x}px`, top: `${y}px`, width: `${size}px`, height: `${size}px` });
      button.append(ink);
      setTimeout(() => ink.remove(), 700);
    };
    document.addEventListener("click", onClick);
    return () => document.removeEventListener("click", onClick);
  }, []);
}

/** A meter made of blocks. */
export function Meter({ label, level }: { label: string; level: number }) {
  return (
    <div className="meterline">
      <span>{label}</span>
      <div className="meter" role="meter" aria-label={label} aria-valuenow={Math.round(Math.sqrt(level) * 100)} aria-valuemin={0} aria-valuemax={100}>
        <i style={{ width: `${Math.min(1, Math.sqrt(level)) * 100}%` }} />
      </div>
    </div>
  );
}

const BARS = Array.from({ length: 56 }, (_, i) => 0.3 + 0.7 * Math.abs(Math.sin(i * 1.7) * Math.cos(i * 0.43)));

/** A row of teeth, driven by what Mimic is sending out. Idles low when silent. */
export function Cava() {
  const loud = Math.min(1, Math.sqrt(useLevels().output) * 1.6);
  return (
    <div className="win cava" aria-hidden="true">
      {BARS.map((bar, i) => (
        <b key={i}><i style={{ height: `${bar * (18 + loud * 82)}%`, animationDelay: `${-(i % 7) * 0.23}s` }} /></b>
      ))}
    </div>
  );
}

/** The pixel head. It swells with your voice. */
export function Head() {
  const loud = Math.min(1, Math.sqrt(useLevels().input) * 1.6);
  return <img className="head" src={head} alt="" style={{ scale: String(1 + loud * 0.18) }} />;
}
