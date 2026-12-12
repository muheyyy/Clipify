import { useEffect, useState } from "react";
import { getVersion } from "@tauri-apps/api/app";
const logo = new URL("../../assets/clipify-icon.png", import.meta.url).href;
import { api } from "../lib/bridge";
import { ACCENTS, QUALITY_PRESETS, estimateMb, matchPreset, uiPrefs } from "../lib/theme";
import type { AppSettings, EngineStats, MonitorInfo, UiPrefs } from "../lib/types";
import { VENDOR_LABEL } from "../lib/types";
import type { UpdateState } from "../lib/update";
import { AudioTracks } from "./AudioTracks";
import { HotkeyInput, Icon, Row, Section, Seg, Slider, Switch } from "./ui";

const SECTIONS = [
  ["language", "Language"],
  ["aufnahme", "Aufnahme"],
  ["qualitaet", "Qualität"],
  ["audio", "Tonspuren"],
  ["hotkeys", "Hotkeys"],
  ["speichern", "Speichern"],
  ["system", "System"],
  ["aussehen", "Aussehen"],
] as const;

const fmtLen = (s: number) => (s < 60 ? `${s} s` : s % 60 === 0 ? `${s / 60} min` : `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")} min`);

export function SettingsView({
  settings,
  stats,
  patch,
  update,
  checkUpdates,
}: {
  settings: AppSettings;
  stats: EngineStats | null;
  patch: (p: Partial<AppSettings>) => Promise<void>;
  update: UpdateState | null;
  checkUpdates: () => Promise<void>;
}) {
  const [monitors, setMonitors] = useState<MonitorInfo[]>([]);
  const [version, setVersion] = useState<string>("");
  const [active, setActive] = useState<string>("aufnahme");
  const [search, setSearch] = useState("");
  useEffect(() => {
    void api.monitors().then(setMonitors).catch(() => undefined);
    void getVersion().then(setVersion).catch(() => undefined);
  }, []);
  // Highlight the section currently at the top of the scroll area.
  useEffect(() => {
    const main = document.querySelector(".settings-content");
    if (!main) return;
    const onScroll = () => {
      const top = main.getBoundingClientRect().top + 80;
      let current: string = SECTIONS[0][0];
      for (const [id] of SECTIONS) {
        const el = document.getElementById(id);
        if (el && el.getBoundingClientRect().top <= top) current = id;
      }
      if (main.scrollTop + main.clientHeight >= main.scrollHeight - 4) current = SECTIONS[SECTIONS.length - 1][0];
      setActive(current);
    };
    main.addEventListener("scroll", onScroll, { passive: true });
    return () => main.removeEventListener("scroll", onScroll);
  }, []);

  useEffect(() => {
    for (const [id, label] of SECTIONS) {
      const section = document.getElementById(id);
      if (section) section.hidden = !!search && !`${label} ${section.textContent ?? ""}`.toLowerCase().includes(search.toLowerCase());
    }
  }, [search, uiPrefs(settings).language]);

  const ui = uiPrefs(settings);
  const setUi = (p: Partial<UiPrefs>) => patch({ ui: { ...ui, ...p } });
  const preset = matchPreset(settings);
  const mon = monitors.find((m) => m.index === settings.monitorIndex) ?? monitors[0];
  const heights = [0, 720, 1080, 1440, 2160].filter((h) => !mon || h === 0 || h < mon.height);

  return (
    <div className="settings">
      <nav className="settings-sidebar">
        <div className="sidebar-search"><Icon name="search" /><input className="input" value={search} onChange={(e) => setSearch(e.target.value)} placeholder="Search settings" /></div>
        <div className="sidebar-caption">CLIPIFY SETTINGS</div>
        {SECTIONS.filter(([id, label]) => !search || `${label} ${document.getElementById(id)?.textContent ?? ""}`.toLowerCase().includes(search.toLowerCase())).map(([id, label]) => (
          <a
            key={id}
            href={`#${id}`}
            className={active === id ? "active" : ""}
            onClick={(e) => {
              e.preventDefault();
              document.getElementById(id)?.scrollIntoView({ behavior: "smooth" });
            }}
          >
            <Icon name={id === "audio" ? "speaker" : id === "hotkeys" ? "game" : id === "aussehen" ? "star" : id === "system" ? "apps" : id === "speichern" ? "folder" : "record"} />{label}
          </a>
        ))}
        <div className="sidebar-version">Clipify <strong>v{version || "…"}</strong><small>Local recording · no account needed</small></div>
      </nav>

      <div className="settings-content">
        <div className="settings-brand"><img src={logo} alt="" /><span>Clipify</span></div>
        <div className="settings-intro"><h1>Settings</h1><p>Make every capture feel like yours.</p></div>
        <Section id="language" title="Language">
          <Row label="App language" hint="Choose the language used throughout Clipify.">
            <Seg<UiPrefs["language"]> value={ui.language} onChange={(language) => void setUi({ language })} options={[{ value: "en", label: "English" }, { value: "de", label: "Deutsch" }]} />
          </Row>
        </Section>
        <Section id="aufnahme" title="Aufnahme">
          <Row
            label="Clip-Länge"
            hint={`${ui.language === "en" ? "How much time is saved retroactively" : "Wie viel Zeit rückwirkend gespeichert wird"} · ${ui.language === "en" ? "about" : "ca."} ${Math.round(
              estimateMb(settings.bitrateKbps, settings.bufferSeconds),
            )} MB ${ui.language === "en" ? "per clip" : "pro Clip"}`}
          >
            <Seg<number>
              value={settings.bufferSeconds}
              onChange={(v) => void patch({ bufferSeconds: v })}
              options={[15, 30, 60, 120, 300].map((v) => ({ value: v, label: fmtLen(v) }))}
            />
          </Row>
          <Row label="Feineinstellung" hint="5 Sekunden bis 10 Minuten">
            <Slider
              value={settings.bufferSeconds}
              min={5}
              max={600}
              step={5}
              format={fmtLen}
              onCommit={(v) => void patch({ bufferSeconds: v })}
            />
          </Row>
          <Row label="Monitor" hint="Welcher Bildschirm aufgenommen wird">
            <select
              className="select"
              value={settings.monitorIndex}
              onChange={(e) => void patch({ monitorIndex: Number(e.target.value) })}
            >
              {monitors.map((m) => (
                <option key={m.index} value={m.index}>
                  Monitor {m.index + 1} · {m.width}×{m.height}
                  {m.primary ? (ui.language === "en" ? " (Primary)" : " (Haupt)") : ""}
                </option>
              ))}
            </select>
          </Row>
          <Row label="Aufnahme beim Start aktivieren" hint="Der Replay-Puffer läuft sofort nach dem Start">
            <Switch checked={settings.autostartBuffer} onChange={(v) => void patch({ autostartBuffer: v })} />
          </Row>
        </Section>

        <Section id="qualitaet" title="Qualität">
          <Row label="Voreinstellung">
            <Seg<string>
              value={preset}
              onChange={(id) => {
                const p = QUALITY_PRESETS.find((q) => q.id === id);
                if (p)
                  void patch({ outputHeight: p.outputHeight, targetFps: p.targetFps, bitrateKbps: p.bitrateKbps });
              }}
              options={[
                ...QUALITY_PRESETS.map((p) => ({ value: p.id as string, label: p.label })),
                ...(preset === "custom" ? [{ value: "custom", label: "Eigene" }] : []),
              ]}
            />
          </Row>
          <Row label="Auflösung" hint="Wird nur herunterskaliert, nie hoch">
            <Seg<number>
              value={heights.includes(settings.outputHeight) ? settings.outputHeight : 0}
              onChange={(v) => void patch({ outputHeight: v })}
              options={heights.map((h) => ({ value: h, label: h === 0 ? "Nativ" : `${h}p` }))}
            />
          </Row>
          <Row label="Bildrate">
            <Seg<number>
              value={settings.targetFps}
              onChange={(v) => void patch({ targetFps: v })}
              options={[30, 60, 120, 144].map((v) => ({ value: v, label: `${v} fps` }))}
            />
          </Row>
          <Row label="Bitrate" hint="Höher = schärfer, aber größere Dateien">
            <Slider
              value={settings.bitrateKbps}
              min={2000}
              max={80000}
              step={1000}
              format={(v) => `${v / 1000} Mbit/s`}
              onCommit={(v) => void patch({ bitrateKbps: v })}
            />
          </Row>
          <Row label="Codec" hint="HEVC halbiert die Dateigröße, wird aber nicht überall abgespielt">
            <Seg<"h264" | "hevc">
              value={settings.codec}
              onChange={(v) => void patch({ codec: v })}
              options={[
                { value: "h264", label: "H.264" },
                { value: "hevc", label: "HEVC" },
              ]}
            />
          </Row>
          {stats && (
            <Row label="Encoder">
              <span className="value" style={{ minWidth: 0 }}>
                {VENDOR_LABEL[stats.encoder.vendor]}
                {stats.encoder.hardware ? " · Hardware" : " · Software"}
              </span>
            </Row>
          )}
        </Section>

        <Section id="audio" title="Tonspuren">
          <AudioTracks settings={settings} patch={patch} />
          {settings.audioTracks.some((t) => t.source === "mic" || t.source === "input") && (
            <Row label="Mikrofon stumm" hint="Auch per Hotkey oder Titelleiste umschaltbar">
              <Switch checked={settings.micMuted} onChange={(v) => void patch({ micMuted: v })} />
            </Row>
          )}
        </Section>

        <Section id="hotkeys" title="Hotkeys">
          <Row label="Clip speichern">
            <HotkeyInput value={settings.hotkeySave} onChange={(v) => patch({ hotkeySave: v })} />
          </Row>
          <Row label="Aufnahme starten / stoppen">
            <HotkeyInput value={settings.hotkeyToggle} onChange={(v) => patch({ hotkeyToggle: v })} />
          </Row>
          <Row label="Screenshot">
            <HotkeyInput value={settings.hotkeyScreenshot} onChange={(v) => patch({ hotkeyScreenshot: v })} />
          </Row>
          <Row label="Mikrofon stumm / aktiv">
            <HotkeyInput value={settings.hotkeyToggleMic} onChange={(v) => patch({ hotkeyToggleMic: v })} />
          </Row>
          <div className="row" style={{ minHeight: 0 }}>
            <small className="meta-line">
              Klicken und Kombination drücken · Esc bricht ab · Entf deaktiviert den Hotkey · F-Tasten gehen auch ohne Modifier
            </small>
          </div>
        </Section>

        <Section id="speichern" title="Speichern">
          <Row label="Speicherort" hint={settings.outputDir}>
            <button className="btn" onClick={() => void api.openFolder()}>
              Öffnen
            </button>
            <button
              className="btn"
              onClick={async () => {
                const dir = await api.pickFolder();
                if (dir) await patch({ outputDir: dir });
              }}
            >
              Ändern
            </button>
          </Row>
          <Row label="Nach Spiel sortieren" hint="Clips landen in Unterordnern pro Spiel">
            <Switch checked={settings.organizeByGame} onChange={(v) => void patch({ organizeByGame: v })} />
          </Row>
          <Row label="Benachrichtigung" hint="Windows-Hinweis nach jedem Clip / Screenshot">
            <Switch checked={settings.saveNotification} onChange={(v) => void patch({ saveNotification: v })} />
          </Row>
          <Row label="Sound beim Speichern">
            <Switch checked={settings.playSaveSound} onChange={(v) => void patch({ playSaveSound: v })} />
          </Row>
          <Row label="Aufnahme-Overlay" hint="Kleiner REC-Hinweis über dem Spiel (nicht im Clip sichtbar)">
            <Switch checked={settings.hudEnabled} onChange={(v) => void patch({ hudEnabled: v })} />
          </Row>
          <Row label="Alte Clips automatisch löschen">
            <select
              className="select"
              value={settings.autoCleanupDays}
              onChange={(e) => void patch({ autoCleanupDays: Number(e.target.value) })}
            >
              <option value={0}>Nie</option>
              <option value={7}>Nach 7 Tagen</option>
              <option value={30}>Nach 30 Tagen</option>
              <option value={90}>Nach 90 Tagen</option>
            </select>
          </Row>
        </Section>

        <Section id="system" title="System">
          <Row label="Version"><span className="value">Clipify {version || "…"}</span></Row>
          <Row label={ui.language === "en" ? "Check for updates" : "Nach Updates suchen"} hint={update?.status === "available" ? (ui.language === "en" ? `Clipify ${update.version} is available on GitHub` : `Clipify ${update.version} ist auf GitHub verfügbar`) : update?.status === "current" ? (ui.language === "en" ? "You're on the latest release" : "Du hast die neueste Version") : update?.status === "error" ? (ui.language === "en" ? `Could not check GitHub: ${update.message}` : `GitHub konnte nicht geprüft werden: ${update.message}`) : (ui.language === "en" ? "Checks GitHub releases at startup and once a day" : "Prüft GitHub-Releases beim Start und einmal täglich")}>
            <button className="btn" disabled={update?.status === "checking"} onClick={() => void checkUpdates()}>{update?.status === "checking" ? (ui.language === "en" ? "Checking…" : "Prüfe…") : (ui.language === "en" ? "Check now" : "Jetzt prüfen")}</button>
            {update?.status === "available" && <button className="btn" onClick={() => void api.openReleasesPage()}>{ui.language === "en" ? "View release" : "Release ansehen"}</button>}
          </Row>
          <Row label="Diagnoseprotokolle" hint="Lokale Aufnahme- und Absturzmeldungen; keine automatische Übertragung">
            <button className="btn" onClick={() => void api.openLogFolder()}>Öffnen</button>
          </Row>
          <Row label="Mit Windows starten">
            <Switch checked={settings.launchAtStartup} onChange={(v) => void patch({ launchAtStartup: v })} />
          </Row>
          <Row label="Minimiert starten" hint="Beim Windows-Start nur im Infobereich (Tray)">
            <Switch checked={settings.startMinimized} onChange={(v) => void patch({ startMinimized: v })} />
          </Row>
          <Row label="Schließen minimiert in den Tray" hint="Die Aufnahme läuft im Hintergrund weiter">
            <Switch checked={settings.minimizeToTray} onChange={(v) => void patch({ minimizeToTray: v })} />
          </Row>
        </Section>

        <Section id="aussehen" title="Aussehen">
          <Row label={ui.language === "en" ? "Autoplay clips" : "Clips automatisch abspielen"} hint={ui.language === "en" ? "Start playback when opening a clip." : "Clips beim Öffnen automatisch abspielen."}>
            <Switch checked={ui.autoPlayClips} onChange={(autoPlayClips) => void setUi({ autoPlayClips })} />
          </Row>
          <Row label="Design">
            <Seg<UiPrefs["theme"]>
              value={ui.theme}
              onChange={(v) => void setUi({ theme: v })}
              options={[
                { value: "system", label: "System" },
                { value: "dark", label: "Dunkel" },
                { value: "oled", label: "OLED" },
                { value: "light", label: "Hell" },
              ]}
            />
          </Row>
          <Row label="Akzentfarbe">
            <div className="swatches">
              {ACCENTS.map((c) => (
                <button
                  key={c}
                  className="swatch"
                  style={{ background: c }}
                  aria-pressed={ui.accent.toLowerCase() === c}
                  onClick={() => void setUi({ accent: c })}
                />
              ))}
              <label
                className="swatch swatch-custom"
                aria-pressed={!ACCENTS.includes(ui.accent.toLowerCase())}
                title="Eigene Farbe"
              >
                <input
                  type="color"
                  value={ui.accent}
                  onChange={(e) => {
                    document.documentElement.style.setProperty("--accent", e.target.value);
                  }}
                  onBlur={(e) => void setUi({ accent: e.target.value })}
                />
              </label>
            </div>
          </Row>
          <Row label="Ecken">
            <Slider
              value={ui.radius}
              min={0}
              max={20}
              format={(v) => `${v} px`}
              width={140}
              onCommit={(v) => void setUi({ radius: v })}
            />
          </Row>
          <Row label="Dichte">
            <Seg<UiPrefs["density"]>
              value={ui.density}
              onChange={(v) => void setUi({ density: v })}
              options={[
                { value: "compact", label: "Kompakt" },
                { value: "normal", label: "Normal" },
                { value: "airy", label: "Luftig" },
              ]}
            />
          </Row>
          <Row label="Schrift">
            <Seg<UiPrefs["font"]>
              value={ui.font}
              onChange={(v) => void setUi({ font: v })}
              options={[
                { value: "system", label: "Standard" },
                { value: "rounded", label: "Display" },
                { value: "mono", label: "Mono" },
              ]}
            />
          </Row>
          <Row label="Vorschaugröße">
            <Seg<UiPrefs["cardSize"]>
              value={ui.cardSize}
              onChange={(v) => void setUi({ cardSize: v })}
              options={[
                { value: "s", label: "Klein" },
                { value: "m", label: "Mittel" },
                { value: "l", label: "Groß" },
              ]}
            />
          </Row>
          <Row label="Clip-Details anzeigen" hint="Titel, Datum und Größe unter den Vorschaubildern">
            <Switch checked={ui.showMeta} onChange={(v) => void setUi({ showMeta: v })} />
          </Row>
        </Section>
      </div>
    </div>
  );
}
