<p align="center">
  <img src="assets/certificated-ai-sloop-tiny.png" alt="Certificated AI Slop" width="650">
</p>

# Clipify

Press **Ctrl + Shift + F8** to save what just happened, or hit **Record** to capture an entire session. Clipify runs locally on Windows and keeps your game, voice chat, music and microphone on separate tracks when you configure them.

**[Download Clipify 3.5.2 for Windows x64](https://github.com/muheyyy/Clipify/releases/download/v3.5.2/Clipify-Native-3.5.2-x64.msi)** · [Release notes](https://github.com/muheyyy/Clipify/releases/tag/v3.5.2) · [Changelog](CHANGELOG.md)

![Clipify library with replay status, Save clip and Record buttons, searchable gameplay clips and favorites](assets/screenshots/clips.png)

**New in 3.5.2** · [StreamMix](#streammix) adds Discord Direct and restores distinct Microphone and Stream labels when Windows registers devices late.

## Save your first clip

1. **Install Clipify.** Run the Windows x64 MSI and open **Clipify** from Start. On a fresh install, replay capture starts automatically. Windows may show an unknown publisher prompt because the MSI has no Authenticode certificate.
2. **Choose what to capture.** Click the sliders at the bottom left. In **Settings → Capture**, choose your monitor and how much history to keep, from **5 seconds to 10 minutes**.
3. **Check your sound.** In **Audio tracks**, add your playback devices and microphone. Speak and check the live microphone meter before you play.
4. **Save a replay.** Once the library shows **Running**, press **Ctrl + Shift + F8** or click **Save clip**. Change the shortcut under **Hotkeys**. Use **Folder** to find the original MP4.

> **Using SteelSeries Sonar?** Route your apps to different Sonar channels first. For example, send VALORANT to Gaming, Discord to Chat and Spotify to Media. In Clipify, add those outputs and the Sonar microphone individually. Keep Sonar routing active and disable any system mix that captures the same audio twice.

## StreamMix

> **Clipify Mixer is experimental.** Check your microphone and playback devices and make a short test clip before streaming. You can use Clipify without the mixer.

Accept the mixer prompt or open **Settings → Audio Tracks → StreamMix**. You can decline and keep your current audio setup. The optional mixer uses [Synchronous Audio Router 0.14.0](https://github.com/eiz/SynchronousAudioRouter/releases/tag/v0.14.0). Save your replay before starting setup.

1. Choose your headphones or speakers and your physical microphone in the mixer.
2. Use the app library to assign games to **Gaming**, Discord to **Chat** and your browser to **Media**. Use **Aux** for anything you want to keep separate. You can also browse to a custom executable.
3. Once all five devices are ready, Clipify assigns the four outputs and **Microphone** to individual tracks and restarts capture. This happens once. You can change the assignments afterward. The OBS stream mix stays separate.

Closing the mixer window keeps audio routing active. Use its tray icon to reopen it or quit.

**Discord Direct** helps prevent voice chat from playing twice during Discord screen sharing. With the mixer running and your Clipify Chat track configured, enable **Settings → Audio Tracks → Discord direct** and choose your physical headphones in Discord. Adjust voice volume in Discord. The Chat track now records Discord, PTB and Canary only. It bypasses Clipify's live monitor and stream sends. Turn the option off with Mixer running to restore the virtual Chat track.

## Trim, mix and share

![Clipify editor with a selected 35-second range and separate Media, Gaming, Chat and Microphone controls](assets/screenshots/editor.png)

- **Trim** with **Mark in** and **Mark out** in half-second steps. Start playback inside the selection to stop at the end marker. Click beyond it to review the rest of the clip.
- **Mix** each track with its own volume slider. Use **M** to mute a track or **S** to hear it alone. For example, mute music while keeping game audio and voice chat.
- **Save selection** remembers the trim without cutting the original. **Export & share** creates a temporary MP4. Choose a target size for sharing and copy the export somewhere permanent if you want to keep it.

## Recording quality and appearance

| Quality | Appearance |
| --- | --- |
| [![Quality settings showing 1080p, 60 fps, H.264 and the NVIDIA encoder](assets/screenshots/quality.png)](assets/screenshots/quality.png) | [![Appearance settings showing Slate with orange accents and five other themes](assets/screenshots/appearance.png)](assets/screenshots/appearance.png) |
| Pick **Low**, **Medium**, **High** or **Ultra**, or set resolution, bitrate and 30, 60 or 120 fps yourself. H.264 works on more devices. HEVC can save space. | Choose **Slate**, **OLED**, **Midnight**, **Aurora**, **Sunset** or **Light**. Adjust the accent color, spacing, corners and thumbnail size. |

Save any replay you want to keep before changing quality. Capture restarts after three seconds. To hear when a clip saves, choose one of five sounds under **Settings → Capture** and use **Preview** to adjust the volume.

## Smart Idle and background recording

Smart Idle pauses replay capture when you lock Windows or after **30 minutes** of inactivity. It resumes when you return. Media playback, audio output, fullscreen apps and controller input can keep capture active. Change the timeout or turn Smart Idle off under **Settings → System**.

> **Pausing clears the unsaved replay.** Saved clips stay on disk, and Smart Idle leaves full recordings running.

On a fresh install, closing the window sends Clipify to the tray. Click the tray icon to reopen it, or right-click to save a clip, open settings or quit. **System → Start with Windows** is preselected on fresh installs. Upgrades keep your preference. Choose **Start minimized to tray** to keep the window hidden.

## Updating to 3.5.2

**Clipify Native is now Clipify.** Your settings and library stay in place. The installer and existing folders still use the Native name for compatibility.

- **From 3.x**, open **Settings → System → Check for updates**. Download the update, save your replay and choose **Install and restart**. Approve the Windows prompt if shown. Automatic checks run at startup and every six hours by default.
- **From 2.x**, save your replay, quit the tray app and run the Windows MSI once. The installer replaces earlier MSI installations. Portable copies remain separate.
- **Manual downloads** only need the MSI. The in-app updater uses the accompanying signature file to verify the version and installer before running it.

[Linux x86_64 community package](https://github.com/muheyyy/Clipify/releases/download/v3.0.5/clipify-native-3.0.5-linux-x86_64.tar.gz) · [Linux source](https://github.com/muheyyy/Clipify/releases/download/v3.0.5/clipify-native-3.0.4-linux-source.tar.gz) · Bundled with 3.0.5, built from 3.0.4.

## Troubleshooting

| Problem | What to check |
| --- | --- |
| A shortcut does nothing | Choose an unused combination in **Settings → Hotkeys**. |
| Capture stopped after a display change | Clipify tries to reconnect automatically. Wait for **Running** and allow the replay buffer to refill. |
| Clips seem to be missing | Click **Folder** in the library. New installations normally use `%USERPROFILE%\Videos\Clipify Native`. |
| An update or recording failed | Check `update.log` or `native.log` in `%LOCALAPPDATA%\Clipify Native`. Remove personal paths before sharing logs in a [bug report](https://github.com/muheyyy/Clipify/issues/new). |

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

Clipify 3.x was previously called Clipify Native. The original Clipify is based on [ClipFlow by jaimitus](https://github.com/jaimitus/ClipFlow). The recording engine is adapted from Clipify. See [LICENSE](LICENSE) for the MIT license. Inter is bundled with the app. Inter and the previous Lato fonts are distributed under the [SIL Open Font License](assets/fonts/Inter-OFL.txt) ([Lato license](assets/fonts/OFL.txt)).
