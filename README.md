<p align="center">
  <img src="assets/certificated-ai-sloop-tiny.png" alt="Certificated AI Slop banner" width="720">
</p>

# Clipify

Clipify is a Windows instant replay app built with Rust, Tauri, and React. It keeps a rolling capture buffer and saves clips with separate audio tracks, so you can adjust Gaming, Chat, Media, and microphone levels in the editor before exporting.

## Screenshots

### Clip library

Search recent captures, check the current recording state, and open a clip for editing.

![Clipify clip library](assets/screenshots/clip-library-wide.png)

### Audio tracks

Keep Gaming, Chat, Media, and other outputs on separate tracks for the clip editor.

![Clipify audio track settings](assets/screenshots/audio-settings-wide.png)

## Features

- Record a display into a rolling buffer and save the last few seconds with a configurable hotkey.
- Capture system audio, selected applications, Windows playback devices, and microphone inputs as separate tracks.
- Mix, mute, and solo tracks in the editor. Save trim positions on the original clip.
- Export a temporary MP4 with an editable file name and a target size of 10, 50, or 100 MB. The default name uses the game and day/month of the clip.
- Optional local noise suppression for microphone tracks and optional live stream mix to a selected audio output.
- Search and organize clips, view recent game activity, and switch recording quality presets.
- English interface by default, with German available in Settings. Clipify runs in the system tray and restores its existing window when opened again.

Clipify does not install virtual audio devices. SteelSeries Sonar outputs can be selected as sources only while those Windows endpoints are available. Sending the stream mix to a virtual microphone requires a separately installed virtual audio cable.

## Build on Windows

Install Node.js, Rust, and the Visual Studio C++ Build Tools with a Windows SDK. Then run:

```powershell
npm ci
npm run typecheck
npm test
npm run tauri build -- --bundles msi
```

The MSI is produced under `src-tauri/target/release/bundle/msi/`. Clipify saves recordings to your Videos folder by default. Change the folder, hotkeys, audio tracks, and recording preset in Settings.

## Project origin and license

Clipify is based on [ClipFlow by jaimitus](https://github.com/jaimitus/ClipFlow). The original copyright notice remains in [LICENSE](LICENSE). This repository is an independent continuation of that MIT-licensed project, not an official SteelSeries product.

Clipify checks GitHub Releases at startup and once a day, and shows a notice when a newer version is available. You can also check from Settings. Download and install newer MSI releases manually; signed automatic installation is not published yet.
