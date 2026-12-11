import { useEffect, useState, type ReactNode } from "react";

/* ------------------------------------------------------------------ icons */

const PATHS: Record<string, ReactNode> = {
  game: <><path d="M7 8h10a4 4 0 0 1 3.8 3l1.2 5a2 2 0 0 1-3.2 2l-2.3-2H7.5l-2.3 2A2 2 0 0 1 2 16l1.2-5A4 4 0 0 1 7 8z" /><path d="M7 12h4M9 10v4" /><circle cx="16" cy="11" r=".7" fill="currentColor" /><circle cx="18" cy="13" r=".7" fill="currentColor" /></>,
  chat: <path d="M4 5h16v12H9l-5 4V5zM8 9h8M8 13h6" />,
  music: <><path d="M9 18V6l10-2v12" /><circle cx="6" cy="18" r="3" /><circle cx="16" cy="16" r="3" /></>,
  keyboard: <><rect x="2" y="5" width="20" height="14" rx="2" /><path d="M5 9h1m3 0h1m3 0h1m3 0h1M5 12h1m3 0h1m3 0h1m3 0h1M7 16h10" /></>,
  record: <circle cx="12" cy="12" r="6" fill="currentColor" stroke="none" />,
  scissors: (
    <>
      <circle cx="6" cy="6" r="3" />
      <circle cx="6" cy="18" r="3" />
      <path d="M20 4 8.1 15.9M14.5 14.5 20 20M8.1 8.1 12 12" />
    </>
  ),
  star: <path d="m12 3 2.8 5.7 6.2.9-4.5 4.4 1 6.2L12 17.3 6.5 20.2l1-6.2L3 9.6l6.2-.9z" />,
  trash: <path d="M4 7h16M10 11v6M14 11v6M5 7l1 13h12l1-13M9 7V4h6v3" />,
  folder: <path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z" />,
  copy: (
    <>
      <rect x="8" y="8" width="12" height="12" rx="2" />
      <path d="M16 8V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h2" />
    </>
  ),
  edit: <path d="M4 20h4L19 9l-4-4L4 16zM14 6l4 4" />,
  x: <path d="M6 6l12 12M18 6 6 18" />,
  min: <path d="M5 12h14" />,
  max: <rect x="5" y="5" width="14" height="14" rx="1" />,
  camera: (
    <>
      <path d="M4 8h3l2-3h6l2 3h3v11H4z" />
      <circle cx="12" cy="13" r="3.5" />
    </>
  ),
  mic: (
    <>
      <rect x="9" y="3" width="6" height="11" rx="3" />
      <path d="M5 11a7 7 0 0 0 14 0M12 18v3" />
    </>
  ),
  micOff: (
    <>
      <path d="M9 9V6a3 3 0 0 1 6 0v5M15 14a3 3 0 0 1-6-2M5 11a7 7 0 0 0 11 5.7M19 11a7 7 0 0 1-.6 2.8M12 18v3M3 3l18 18" />
    </>
  ),
  chevL: <path d="m15 6-6 6 6 6" />,
  plus: <path d="M12 5v14M5 12h14" />,
  speaker: <path d="M4 9v6h4l5 4V5L8 9zM16.5 8.5a5 5 0 0 1 0 7M19 6a8.5 8.5 0 0 1 0 12" />,
  apps: (
    <>
      <rect x="4" y="4" width="7" height="7" rx="1.5" />
      <rect x="13" y="4" width="7" height="7" rx="1.5" />
      <rect x="4" y="13" width="7" height="7" rx="1.5" />
      <rect x="13" y="13" width="7" height="7" rx="1.5" />
    </>
  ),
  grip: <path d="M9 6h.01M9 12h.01M9 18h.01M15 6h.01M15 12h.01M15 18h.01" strokeWidth={3} />,
  download: <path d="M12 4v11m0 0 4-4m-4 4-4-4M5 19h14" />,
  chevR: <path d="m9 6 6 6-6 6" />,
  search: (
    <>
      <circle cx="11" cy="11" r="6" />
      <path d="m20 20-4.5-4.5" />
    </>
  ),
};

export function Icon({ name, size = 16 }: { name: keyof typeof PATHS | string; size?: number }) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth={1.8}
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden
    >
      {PATHS[name]}
    </svg>
  );
}

/* --------------------------------------------------------------- controls */

export function Switch({ checked, onChange }: { checked: boolean; onChange: (v: boolean) => void }) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      className="switch"
      onClick={() => onChange(!checked)}
    />
  );
}

export function Seg<T extends string | number>({
  value,
  options,
  onChange,
}: {
  value: T;
  options: { value: T; label: string }[];
  onChange: (v: T) => void;
}) {
  return (
    <div className="seg" role="group">
      {options.map((o) => (
        <button
          key={String(o.value)}
          type="button"
          aria-pressed={o.value === value}
          onClick={() => onChange(o.value)}
        >
          {o.label}
        </button>
      ))}
    </div>
  );
}

/** Range input that only commits on release (no backend spam while dragging). */
export function Slider({
  value,
  min,
  max,
  step = 1,
  onCommit,
  format,
  width = 180,
  live = false,
  resetTo,
}: {
  value: number;
  min: number;
  max: number;
  step?: number;
  onCommit: (v: number) => void;
  format?: (v: number) => string;
  width?: number;
  /** Report every change (not only on release), e.g. for audio mixing. */
  live?: boolean;
  /** Double click jumps back to this value. */
  resetTo?: number;
}) {
  const [v, setV] = useState(value);
  useEffect(() => setV(value), [value]);
  const fill = ((v - min) / (max - min)) * 100;
  const commit = () => v !== value && onCommit(v);
  return (
    <>
      <input
        type="range"
        min={min}
        max={max}
        step={step}
        value={v}
        style={{ width, ["--fill" as string]: `${fill}%` }}
        onChange={(e) => {
          const n = Number(e.target.value);
          setV(n);
          if (live) onCommit(n);
        }}
        onDoubleClick={() => {
          if (resetTo === undefined) return;
          setV(resetTo);
          onCommit(resetTo);
        }}
        onPointerUp={commit}
        onKeyUp={commit}
      />
      <span className="value">{format ? format(v) : v}</span>
    </>
  );
}

export function Row({ label, hint, children }: { label: string; hint?: ReactNode; children: ReactNode }) {
  return (
    <div className="row">
      <div className="row-label">
        <b>{label}</b>
        {hint && <small>{hint}</small>}
      </div>
      <div className="row-ctl">{children}</div>
    </div>
  );
}

export function Section({ id, title, children }: { id: string; title: string; children: ReactNode }) {
  return (
    <section className="section" id={id}>
      <h3>{title}</h3>
      <div className="panel">{children}</div>
    </section>
  );
}

export function Keys({ combo }: { combo: string }) {
  if (!combo) return <span style={{ color: "var(--faint)" }}>Aus</span>;
  return (
    <span className="kbd">
      {combo.split("+").map((k) => (
        <span key={k}>{k}</span>
      ))}
    </span>
  );
}

/* ---------------------------------------------------------- hotkey input */

const MODIFIER_CODES = new Set([
  "ControlLeft",
  "ControlRight",
  "AltLeft",
  "AltRight",
  "ShiftLeft",
  "ShiftRight",
  "MetaLeft",
  "MetaRight",
]);

/** KeyboardEvent → accelerator string understood by tauri-plugin-global-shortcut. */
export function toAccelerator(e: Pick<KeyboardEvent, "code" | "ctrlKey" | "altKey" | "shiftKey" | "metaKey">): string | null {
  if (MODIFIER_CODES.has(e.code)) return null;
  let key: string | null = null;
  const c = e.code;
  if (/^Key[A-Z]$/.test(c)) key = c.slice(3);
  else if (/^Digit[0-9]$/.test(c)) key = c.slice(5);
  else if (/^F([1-9]|1[0-9]|2[0-4])$/.test(c)) key = c;
  else if (/^Numpad[0-9]$/.test(c)) key = c;
  else {
    const map: Record<string, string> = {
      Space: "Space",
      Enter: "Enter",
      Tab: "Tab",
      Insert: "Insert",
      Home: "Home",
      End: "End",
      PageUp: "PageUp",
      PageDown: "PageDown",
      ArrowUp: "Up",
      ArrowDown: "Down",
      ArrowLeft: "Left",
      ArrowRight: "Right",
      PrintScreen: "PrintScreen",
      Pause: "Pause",
      Minus: "Minus",
      Equal: "Equal",
      Comma: "Comma",
      Period: "Period",
      Slash: "Slash",
      Backquote: "Backquote",
      NumpadAdd: "NumpadAdd",
      NumpadSubtract: "NumpadSubtract",
      NumpadMultiply: "NumpadMultiply",
    };
    key = map[c] ?? null;
  }
  if (!key) return null;
  const mods = [e.ctrlKey && "Ctrl", e.altKey && "Alt", e.shiftKey && "Shift", e.metaKey && "Super"].filter(
    Boolean,
  ) as string[];
  return [...mods, key].join("+");
}

export function HotkeyInput({ value, onChange }: { value: string; onChange: (v: string) => Promise<void> | void }) {
  const [listening, setListening] = useState(false);

  useEffect(() => {
    if (!listening) return;
    const onKey = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      if (e.code === "Escape") return setListening(false);
      if (!e.ctrlKey && !e.altKey && !e.shiftKey && !e.metaKey && (e.code === "Backspace" || e.code === "Delete")) {
        setListening(false);
        void onChange("");
        return;
      }
      const acc = toAccelerator(e);
      if (acc) {
        setListening(false);
        void onChange(acc);
      }
    };
    const cancel = () => setListening(false);
    window.addEventListener("keydown", onKey, true);
    window.addEventListener("blur", cancel);
    return () => {
      window.removeEventListener("keydown", onKey, true);
      window.removeEventListener("blur", cancel);
    };
  }, [listening, onChange]);

  return (
    <button
      type="button"
      className={`btn hotkey ${listening ? "listening" : ""}`}
      onClick={() => setListening((l) => !l)}
      title="Klicken und Tastenkombination drücken · Esc = abbrechen · Entf = deaktivieren"
    >
      {listening ? "Taste drücken…" : <Keys combo={value} />}
    </button>
  );
}
