export type Language = "en" | "de";

// Keep the original German interface strings as keys while the UI is migrated.
// Unknown text (clip names, device names, games) is left untouched.
const deToEn: Record<string, string> = {
  "Einstellungen": "Settings", "Aufnahme": "Capture", "Qualität": "Quality", "Tonspuren": "Audio tracks",
  "Speichern": "Storage", "Aussehen": "Appearance", "Clip-Länge": "Clip length",
  "Feineinstellung": "Fine tuning", "5 Sekunden bis 10 Minuten": "5 seconds to 10 minutes",
  "Welcher Bildschirm aufgenommen wird": "Choose the display to capture",
  "Aufnahme beim Start aktivieren": "Start recording on launch",
  "Der Replay-Puffer läuft sofort nach dem Start": "Start the replay buffer when Clipify opens",
  "Voreinstellung": "Preset", "Auflösung": "Resolution", "Bildrate": "Frame rate",
  "Wird nur herunterskaliert, nie hoch": "Only scales down, never up",
  "Höher = schärfer, aber größere Dateien": "Higher is sharper, but uses more storage",
  "HEVC halbiert die Dateigröße, wird aber nicht überall abgespielt": "HEVC makes smaller files but may not play everywhere",
  "Mikrofon stumm": "Mute microphone", "Auch per Hotkey oder Titelleiste umschaltbar": "Also available from the shortcut or title bar",
  "Clip speichern": "Save clip", "Aufnahme starten / stoppen": "Start / stop capture",
  "Mikrofon stumm / aktiv": "Mute / unmute microphone", "Speicherort": "Save location",
  "Öffnen": "Open", "Ändern": "Change", "Nach Spiel sortieren": "Organize by game",
  "Clips landen in Unterordnern pro Spiel": "Save clips in a folder for each game",
  "Benachrichtigung": "Notification", "Windows-Hinweis nach jedem Clip / Screenshot": "Windows notification after each clip or screenshot",
  "Sound beim Speichern": "Save sound", "Aufnahme-Overlay": "Capture overlay",
  "Kleiner REC-Hinweis über dem Spiel (nicht im Clip sichtbar)": "Small REC indicator over the game (not recorded)",
  "Alte Clips automatisch löschen": "Automatically delete old clips",
  "Nie": "Never", "Nach 7 Tagen": "After 7 days", "Nach 30 Tagen": "After 30 days", "Nach 90 Tagen": "After 90 days",
  "Mit Windows starten": "Start with Windows", "Minimiert starten": "Start minimized",
  "Diagnoseprotokolle": "Diagnostic logs", "Lokale Aufnahme- und Absturzmeldungen; keine automatische Übertragung": "Local capture and crash messages; never uploaded automatically",
  "Beim Windows-Start nur im Infobereich (Tray)": "Start in the system tray at sign-in",
  "Schließen minimiert in den Tray": "Close to tray", "Die Aufnahme läuft im Hintergrund weiter": "Capture continues in the background",
  "Design": "Theme", "Akzentfarbe": "Accent color", "Eigene Farbe": "Custom color",
  "Ecken": "Corners", "Dichte": "Density", "Schrift": "Font", "Vorschaugröße": "Preview size",
  "Clip-Details anzeigen": "Show clip details", "Titel, Datum und Größe unter den Vorschaubildern": "Show title, date and size below thumbnails",
  "System": "System", "Dunkel": "Dark", "Hell": "Light", "Standard": "Default",
  "Kompakt": "Compact", "Normal": "Normal", "Luftig": "Spacious", "Klein": "Small", "Mittel": "Medium", "Groß": "Large",
  "Niedrig": "Low", "Hoch": "High", "Eigene": "Custom", "Nativ": "Native",
  "Persönlicher Mix": "Personal mix", "Persönlicher Mix aus": "Personal mix off",
  "Nicht verfügbarer Ausgang": "Unavailable output", "Stream-Mix aus": "Stream mix off",
  "Persönlicher Mix und Stream-Mix brauchen verschiedene Ausgänge.": "Personal and stream mixes need different outputs.",
  "Geräte aktualisieren": "Refresh devices", "Aktualisieren": "Refresh",
  "keine App gewählt": "No app selected", "Audioeingang wählen": "Choose audio input",
  "Audioausgang wählen": "Choose audio output", "Nicht verfügbarer Audioausgang": "Unavailable audio output",
  "Nicht verfügbarer Eingang": "Unavailable input", "Quelle bearbeiten": "Edit source",
  "Spursymbol": "Track icon", "Symbol": "Icon", "Spiel": "Game", "Musik": "Music", "Mikrofon": "Microphone",
  "Lautsprecher": "Speakers", "Ganzer PC": "Whole PC", "Anwendungen": "Applications", "Audioeingang": "Audio input", "Audioausgang": "Audio output",
  "Nimmt alles auf, was über diesen Windows Audioausgang läuft.": "Records everything playing through this Windows output.",
  "Alles, was über deine Lautsprecher bzw. dein Headset läuft.": "Everything playing through your speakers or headset.",
  "Standard-Mikrofon von Windows. Stummschalten per Hotkey oder Titelleiste.": "Uses the Windows default microphone. Mute from the shortcut or title bar.",
  "KI-Rauschunterdrückung": "AI noise suppression", "In Stream-Mix": "In stream mix",
  "Stream-Lautstärke": "Stream volume", "Im persönlichen Mix": "In personal mix",
  "Persönliche Lautstärke": "Personal volume", "Spur entfernen": "Remove track",
  "Tonspur hinzufügen": "Add audio track", "Entfernen": "Remove", "Liste aktualisieren": "Refresh list",
  "Kanäle für Spiel, Chat, Musik oder weitere Apps anlegen:": "Add channels for games, chat, music or other apps:",
  "Noch keine Clips": "No clips yet", "Suchen…": "Search…", "Alle": "All", "Favoriten": "Favorites",
  "Neueste": "Newest", "Älteste": "Oldest", "Längste": "Longest", "Größte": "Largest",
  "Ordner": "Folder", "Löschen": "Delete", "Favorit": "Favorite", "Merken": "Favorite",
  "Pausiert": "Paused", "Aufnahme stoppen": "Stop capture", "Aufnahme starten": "Start capture",
  "Mikrofon aktivieren": "Unmute microphone", "Mikrofon stummschalten": "Mute microphone",
  "Screenshot gespeichert": "Screenshot saved", "Minimieren": "Minimize", "Maximieren": "Maximize", "Schließen": "Close",
  "Doppelklick zum Umbenennen": "Double click to rename", "Vorheriger (Alt+←)": "Previous (Alt+←)",
  "Ziehen, um den Clip in Discord, Explorer, Browser … abzulegen": "Drag the clip into Discord, Explorer or a browser",
  "Nächster (Alt+→)": "Next (Alt+→)", "Schließen (Esc)": "Close (Esc)",
  "Auswahl speichern": "Save selection", "Auswahl": "Selection",
  "wird geladen …": "Loading…", "Spuren konnten nicht geladen werden – Wiedergabe über das Video.": "Audio tracks could not be loaded; playing the video audio.",
  "Zurücksetzen": "Reset", "Stummschaltung aufheben": "Unmute", "Stumm": "Mute",
  "Exportieren & teilen": "Export & share", "Exportieren": "Export", "Umbenennen": "Rename",
  "Auswahl am Originalclip gespeichert": "Selection saved on the original clip",
  "Aus Favoriten entfernt": "Removed from favorites", "Zu Favoriten hinzugefügt": "Added to favorites",
  "Clip gelöscht": "Clip deleted", "Umbenannt": "Renamed",
  "Auswahl mit deinem Spur-Mix exportieren (Original, 10, 50 oder 100 MB) und per Drag & Drop teilen": "Export the selection with your track mix and drag it to share",
  "Kopieren": "Copy", "In Zwischenablage kopiert": "Copied to clipboard",
  "Andere Größe": "Change size", "Dateiname": "File name", "Dateigröße wählen": "Choose file size",
  "Volle Qualität, Video wird nicht neu kodiert.": "Full quality, video is not re-encoded.",
  "Ziehen zum Teilen": "Drag to share", "Im Ordner": "Show in folder",
  "Zieh den Clip in einen Discord-Chat, den Explorer oder einen Browser-Upload. Die temporäre Datei wird nach 24 Stunden entfernt.": "Drag the clip into a Discord chat, Explorer or a browser upload. The temporary file is removed after 24 hours.",
  "Gibt die gewählten Spuren auf deinem Headset oder Lautsprecher wieder. Für SteelSeries Sonar Gaming, Chat, Media und Aux je eine Spur mit dem passenden Audioausgang anlegen.": "Plays selected tracks on your headset or speakers. For SteelSeries Sonar Gaming, Chat, Media and Aux, add one track for each matching output.",
  "Mischt die ausgewählten Spuren live auf einen Audioausgang. Für OBS oder Discord „CABLE Input“ wählen und dort „CABLE Output“ als Mikrofon einstellen. SteelSeries Ausgänge können als Quellen dienen, solange deren Treiber und Routing funktionieren. Der Stream-Mix läuft, solange der Replay-Puffer aktiv ist.": "Mixes selected tracks live to one audio output. For OBS or Discord, choose CABLE Input here and CABLE Output as the microphone there. SteelSeries outputs work as sources while their drivers and routing are active. The stream mix runs while replay capture is active.",
};

const enToDe: Record<string, string> = {
  "Settings": "Einstellungen", "Language": "Sprache", "App language": "App-Sprache",
  "Choose the language used throughout Clipify.": "Wähle die Sprache für Clipify.",
  "Search settings": "Einstellungen suchen", "CLIPIFY SETTINGS": "CLIPIFY-EINSTELLUNGEN",
  "Local recording · no account needed": "Lokale Aufnahme · kein Konto nötig",
  "Make every capture feel like yours.": "Richte deine Aufnahmen nach deinen Wünschen ein.",
  "Your saved moments, ready to edit and share.": "Deine Clips zum Bearbeiten und Teilen.",
};

const reverse = Object.fromEntries(Object.entries(deToEn).map(([de, en]) => [en, de]));

export function translate(value: string, language: Language): string {
  const trimmed = value.trim();
  const translated = language === "en" ? deToEn[trimmed] : enToDe[trimmed] ?? reverse[trimmed];
  if (translated) return value.replace(trimmed, translated);
  if (language === "en") {
    return value
      .replace(/Klicken und Kombination drücken · Esc bricht ab · Entf deaktiviert den Hotkey · F-Tasten gehen auch ohne Modifier/g,
        "Click and press a shortcut · Esc cancels · Delete clears it · F-keys work without modifiers")
      .replace(/Auswahl ([\d:.]+) · I \/ O setzt Start \/ Ende/g, "Selection $1 · I / O sets start / end")
      .replace(/Passt schon in (\d+) MB – volle Qualität\./g, "Already fits in $1 MB – full quality.")
      .replace(/Wird auf unter (\d+) MB verkleinert \(Auflösung\/Bitrate passen sich an\)\./g, "Reduced to under $1 MB (resolution and bitrate adjust).")
      .replace(/Exportiere … (\d+) %/g, "Exporting… $1%")
      .replace(/Clip gespeichert ·/g, "Clip saved ·");
  }
  return value;
}

const textSources = new WeakMap<Text, { source: string; rendered: string }>();
const attributeSources = new WeakMap<Element, Map<string, { source: string; rendered: string }>>();
let observer: MutationObserver | undefined;

/** Localize legacy labels without changing clip, game or device data. */
export function applyLanguage(language: Language) {
  const root = document.getElementById("root");
  if (!root) return;
  document.documentElement.lang = language;
  const visit = (node: Node) => {
    if (node.nodeType === Node.TEXT_NODE) {
      const text = node as Text;
      const current = text.data;
      const last = textSources.get(text);
      const source = last?.rendered === current ? last.source : current;
      const rendered = translate(source, language);
      textSources.set(text, { source, rendered });
      if (current !== rendered) text.data = rendered;
    } else if (node instanceof Element) {
      const attrs = attributeSources.get(node) ?? new Map();
      for (const key of ["title", "placeholder", "aria-label"]) {
        const current = node.getAttribute(key);
        if (current === null) continue;
        const last = attrs.get(key);
        const source = last?.rendered === current ? last.source : current;
        const rendered = translate(source, language);
        attrs.set(key, { source, rendered });
        if (current !== rendered) node.setAttribute(key, rendered);
      }
      attributeSources.set(node, attrs);
      for (const child of node.childNodes) visit(child);
    }
  };
  observer?.disconnect();
  visit(root);
  observer = new MutationObserver((changes) => {
    observer?.disconnect();
    for (const change of changes) {
      if (change.type === "characterData") visit(change.target);
      else if (change.type === "attributes") visit(change.target);
      else for (const node of change.addedNodes) visit(node);
    }
    observer?.observe(root, { subtree: true, childList: true, characterData: true, attributes: true, attributeFilter: ["title", "placeholder", "aria-label"] });
  });
  observer.observe(root, { subtree: true, childList: true, characterData: true, attributes: true, attributeFilter: ["title", "placeholder", "aria-label"] });
}
