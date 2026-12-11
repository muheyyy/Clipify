import { describe, expect, it } from "vitest";
import { translate } from "./i18n";

describe("language labels", () => {
  it("uses English for existing German settings labels", () => {
    expect(translate("Aufnahme", "en")).toBe("Capture");
    expect(translate("  Tonspuren  ", "en")).toBe("  Audio tracks  ");
  });
  it("restores German and leaves user data alone", () => {
    expect(translate("Settings", "de")).toBe("Einstellungen");
    expect(translate("VALORANT", "en")).toBe("VALORANT");
  });
});
