<p align="center">
  <img src="assets/certificated-ai-sloop-tiny.png" alt="Certificated AI Slop" width="650">
</p>

# Clipify

Save the last few seconds of gameplay with **Ctrl + Shift + F8**. Trim the replay, adjust game audio, voice chat, music and microphone levels separately, then export a clip to share.

**[Download Clipify 3.2.4 for Windows x64](https://github.com/muheyyy/Clipify/releases/download/v3.2.4/Clipify-Native-3.2.4-x64.msi)** · [Release notes](https://github.com/muheyyy/Clipify/releases/tag/v3.2.4) · [Changelog](CHANGELOG.md)

[Linux x86_64 community package](https://github.com/muheyyy/Clipify/releases/download/v3.0.5/clipify-native-3.0.5-linux-x86_64.tar.gz) · [Linux source](https://github.com/muheyyy/Clipify/releases/download/v3.0.5/clipify-native-3.0.4-linux-source.tar.gz) · Bundled with 3.0.5, built from 3.0.4.

![Clipify Native clip library with recording status, search and favorites](assets/screenshots/clips.png)

## Recording and appearance

**Smart Idle** is on by default. Change the 30-minute timeout or disable it under **Settings → System**. Locking Windows or going idle clears the unsaved replay and pauses capture until you return. Full recordings continue. Media playback, audio output, fullscreen apps and controller input can keep replay capture active.

Open **Settings** using the sliders icon at the bottom left. Select **Appearance → Slate** for the new color theme. Upgrades keep your previous theme.

Clipify saves game names with new clips even when per-game folders are off. It remembers the last detected game for 30 seconds when you switch windows.

Choose Sage, Phoenix, Waylay, Jett or Tejo under **Settings → Capture → Sound effect**. Use **Preview** to check the volume.

Choose a preset or set your resolution, frame rate, bitrate and codec. Pick one of six themes and customize the accent color, spacing and thumbnail size.

| Recording quality | Appearance |
| --- | --- |
| [![Quality settings with H.264 and 1080p selected](assets/screenshots/quality.png)](assets/screenshots/quality.png) | [![OLED, Midnight, Aurora, Sunset and Light themes](assets/screenshots/appearance.png)](assets/screenshots/appearance.png) |

**Already using Clipify Native?** Go to **Settings → System → Check for updates**. Download the update, save your replay and choose **Install and restart**. Approve the Windows prompt if shown.

## Get started

1. Save your replay and quit Clipify, including any tray instance. Run **Clipify-Native-3.2.4-x64.msi** and open Clipify from Start. The installer replaces earlier Clipify MSI installations. A manually extracted portable copy remains separate. Windows may show an unknown publisher prompt because the MSI has no Authenticode certificate.
2. Open **Settings → Capture** to select a monitor and replay length. Choose your recording preset under **Quality**.
3. Choose your sources under **Audio tracks**. For separate SteelSeries Sonar channels, select the individual outputs and disable any overlapping system mix to avoid doubled audio. Sonar routing must be active.
4. Recording starts automatically on a fresh install. If recording is off, click **Start capture**. Press **Ctrl + Shift + F8** to save a clip or change the shortcut under **Hotkeys**.
5. Open a clip in **Clips** to edit it. On first launch, Native uses your old Clipify library when the configured folder exists. Existing Native settings take priority. For a fresh install the library is in `%USERPROFILE%\Videos\Clipify Native`.

## Startup and system tray

On a fresh install, Clipify starts recording when opened, keeps recording when closed to the tray and checks for updates automatically. Red dots mark **Capture**, **Quality**, **Audio tracks** and **System** until you visit each section. Upgrading preserves your current settings.

To launch Clipify at sign-in, enable **Settings → System → Start with Windows**. Turn on **Start minimized to tray** to keep the window hidden at sign-in. Opening Clipify manually still shows the window.

Enable **Settings → System → Close to system tray** to keep recording after closing the window. Left-click the tray icon or launch Clipify again to reopen it. Right-click for **Open Clipify**, **Settings**, **Save clip**, or **Quit Clipify**.

Quitting clears the unsaved replay buffer. Save any moment you want to keep first. If capture is interrupted, Clipify attempts to reconnect. The buffer may need to refill.

## Updates

Clipify 2.x users need to download the Native installer once. In Native, open **Settings → System → Updates**. By default the app checks GitHub at startup and every six hours. A newer stable release adds an **Update** button in the header. Download it inside Clipify, save any unsaved replay, then choose **Install and restart**. Windows may ask for administrator approval.

Clipify verifies a detached signature over the version and MSI before installation. If installation fails, check the update.log and native.log files in the Clipify Native folder under Local AppData.

## Troubleshooting

- If the shortcut is already taken, choose a different combination in **Hotkeys**.
- If the tray icon is hidden, check the Windows notification area overflow.
- Settings and the diagnostic log are stored in `%LOCALAPPDATA%\Clipify Native`. Review `native.log` for personal paths before sharing it with a bug report.

## Build and test

Use the Windows x64 Rust MSVC toolchain with Visual Studio C++ Build Tools and the Windows SDK. Set the RC environment variable to the path of rc.exe for a nonstandard SDK installation.

```powershell
cargo build --locked --release
cargo test --locked --release --bin clipify-native
cargo test --locked --release --bin clipify-native --features headless-sim automatic_restart
```

The executable is written to `target/release/clipify-native.exe`. The simulation checks recording recovery without capturing the desktop. Some hardware and file tests are ignored by default.

## Memory diagnostics

**Settings → System** shows the app working set and the part occupied by replay packets. Expect memory to grow until the replay fills. The rest includes the capture pipeline, interface, editor and Windows libraries.

Developers can run the optional memory probe from a Windows terminal. It keeps recordings in memory and does not save clips. The default probe runs four video-only cycles. Pass `--stress` for twenty quick cycles or `--full` for a three-minute test with the audio tracks from local settings, including the microphone if configured.

```powershell
cargo run --locked --release --example memory_probe
```

## Credits and licensing

Clipify Native continues Clipify, which is based on [ClipFlow by jaimitus](https://github.com/jaimitus/ClipFlow). The recording engine is adapted from Clipify. See [LICENSE](LICENSE) for the MIT license. Inter is bundled with the app. Inter and the previous Lato fonts are distributed under the [SIL Open Font License](assets/fonts/Inter-OFL.txt) ([Lato license](assets/fonts/OFL.txt)).
