import type { AppSettings, UiPrefs } from "./types";

export const DEFAULT_UI: UiPrefs = {
  language: "en",
  autoPlayClips: false,
  theme: "dark",
  accent: "#5865f2",
  radius: 12,
  density: "normal",
  font: "system",
  cardSize: "m",
  showMeta: true,
};

export const ACCENTS = [
  "#8b7bff", // violet
  "#4f9dff", // blue
  "#22c3a6", // teal
  "#5ad16b", // green
  "#f5b041", // amber
  "#ff6b5a", // coral
  "#ff5fa2", // pink
  "#e6e6e6", // mono
];

export function uiPrefs(s: Pick<AppSettings, "ui"> | null): UiPrefs {
  return { ...DEFAULT_UI, ...(s?.ui ?? {}) };
}

/** Relative luminance, used to pick readable text on the accent colour. */
export function luminance(hex: string): number {
  const m = /^#?([0-9a-f]{6})$/i.exec(hex.trim());
  if (!m) return 0;
  const n = parseInt(m[1], 16);
  const ch = [(n >> 16) & 255, (n >> 8) & 255, n & 255].map((v) => {
    const c = v / 255;
    return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * ch[0] + 0.7152 * ch[1] + 0.0722 * ch[2];
}

const FONTS: Record<UiPrefs["font"], string> = {
  system: `"Segoe UI Variable Text", "Segoe UI", Inter, system-ui, sans-serif`,
  mono: `"Cascadia Code", "JetBrains Mono", ui-monospace, Consolas, monospace`,
  rounded: `"Segoe UI Variable Display", "Nunito", "Segoe UI", system-ui, sans-serif`,
};

const DENSITY: Record<UiPrefs["density"], number> = { compact: 0.8, normal: 1, airy: 1.25 };
const CARD: Record<UiPrefs["cardSize"], number> = { s: 190, m: 250, l: 340 };

export function resolvedTheme(t: UiPrefs["theme"]): "dark" | "light" | "oled" {
  if (t !== "system") return t;
  return window.matchMedia?.("(prefers-color-scheme: light)").matches ? "light" : "dark";
}

/** Writes the prefs onto <html> as data attributes + CSS custom properties. */
export function applyUi(p: UiPrefs) {
  const root = document.documentElement;
  root.dataset.theme = resolvedTheme(p.theme);
  root.style.setProperty("--accent", p.accent);
  root.style.setProperty("--accent-fg", luminance(p.accent) > 0.45 ? "#111" : "#fff");
  root.style.setProperty("--radius", `${p.radius}px`);
  root.style.setProperty("--d", String(DENSITY[p.density]));
  root.style.setProperty("--font", FONTS[p.font]);
  root.style.setProperty("--card", `${CARD[p.cardSize]}px`);
}

/** SteelSeries-style quality presets. */
export const QUALITY_PRESETS = [
  { id: "low", label: "Niedrig", outputHeight: 720, targetFps: 30, bitrateKbps: 6000 },
  { id: "medium", label: "Mittel", outputHeight: 1080, targetFps: 60, bitrateKbps: 12000 },
  { id: "high", label: "Hoch", outputHeight: 0, targetFps: 60, bitrateKbps: 25000 },
  { id: "ultra", label: "Ultra", outputHeight: 0, targetFps: 60, bitrateKbps: 50000 },
] as const;

export function matchPreset(s: Pick<AppSettings, "outputHeight" | "targetFps" | "bitrateKbps">) {
  return (
    QUALITY_PRESETS.find(
      (p) =>
        p.outputHeight === s.outputHeight &&
        p.targetFps === s.targetFps &&
        p.bitrateKbps === s.bitrateKbps,
    )?.id ?? "custom"
  );
}

/** Rough size of one clip, so the user sees what a setting costs. */
export function estimateMb(bitrateKbps: number, seconds: number): number {
  return ((bitrateKbps + 160) * seconds) / 8 / 1024;
}
