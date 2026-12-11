import { describe, expect, it } from "vitest";
import { toAccelerator } from "../components/ui";
import { DEFAULT_UI, QUALITY_PRESETS, estimateMb, luminance, matchPreset, uiPrefs } from "./theme";

const key = (code: string, mods: Partial<Record<"ctrlKey" | "altKey" | "shiftKey" | "metaKey", boolean>> = {}) => ({
  code,
  ctrlKey: false,
  altKey: false,
  shiftKey: false,
  metaKey: false,
  ...mods,
});

describe("toAccelerator", () => {
  it("builds modifier combos in a stable order", () => {
    expect(toAccelerator(key("KeyC", { altKey: true, shiftKey: true, ctrlKey: true }))).toBe("Ctrl+Alt+Shift+C");
  });
  it("supports digits, F-keys and named keys", () => {
    expect(toAccelerator(key("Digit1", { altKey: true }))).toBe("Alt+1");
    expect(toAccelerator(key("F9"))).toBe("F9");
    expect(toAccelerator(key("ArrowUp", { ctrlKey: true }))).toBe("Ctrl+Up");
  });
  it("ignores lone modifiers and unknown keys", () => {
    expect(toAccelerator(key("AltLeft", { altKey: true }))).toBeNull();
    expect(toAccelerator(key("IntlBackslash"))).toBeNull();
  });
});

describe("theme helpers", () => {
  it("fills missing ui prefs with defaults", () => {
    expect(uiPrefs({ ui: null })).toEqual(DEFAULT_UI);
    expect(uiPrefs({ ui: { accent: "#ffffff" } }).accent).toBe("#ffffff");
  });
  it("picks dark text on light accents", () => {
    expect(luminance("#ffffff")).toBeGreaterThan(0.9);
    expect(luminance("#000000")).toBe(0);
  });
  it("matches quality presets exactly, else custom", () => {
    const hi = QUALITY_PRESETS[2];
    expect(matchPreset(hi)).toBe("high");
    expect(matchPreset({ ...hi, bitrateKbps: 1234 })).toBe("custom");
  });
  it("estimates clip size", () => {
    expect(Math.round(estimateMb(8000, 60))).toBe(60);
  });
});
