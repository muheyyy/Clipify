<p align="center">
  <img src="assets/certificated-ai-sloop-tiny.png" alt="Certificated AI Slop" width="650">
</p>

# Clipify

Press **Ctrl + Shift + F8** to save what just happened, or hit **Record** to capture an entire session. Clipify runs locally on Windows and keeps your game, voice chat, music and microphone on separate tracks when you configure them.

**[Download Clipify 4.0.0 for Windows x64](https://github.com/muheyyy/Clipify/releases/download/v4.0.0/Clipify-Setup-4.0.0-x64.exe)** · [Release notes](https://github.com/muheyyy/Clipify/releases/tag/v4.0.0) · [Changelog](CHANGELOG.md)

![Clipify library with replay status, Save clip and Record buttons, searchable gameplay clips and favorites](assets/screenshots/clips.png)

**New in 4.0.0** · Watch live audio levels on every recording track, adjust the mix in the editor and drag a preview to share the exported MP4. [Clipify Mixer](#clipify-mixer) adds clearer device controls and recovery when Steam takes over playback.

**VALORANT** · Under **Settings → Quality → Stretch to screen**, narrower fullscreen gameplay fills a 16:9 recording. This is on by default for VALORANT only. Turn it off to keep the original proportions. Changing capture resolution can reset the replay buffer.


## Save your first clip

1. **Install Clipify.** Run the Windows x64 Setup EXE, approve the administrator prompt and open **Clipify** from Start. On a fresh install, replay capture starts automatically. Windows may show an unknown publisher prompt because the installers have no Authenticode certificate.
2. **Choose what to capture.** Click the sliders at the bottom left. In **Settings → Capture**, choose your monitor and how much history to keep, from **5 seconds to 10 minutes**.
3. **Check your sound.** In **Audio tracks**, add your playback devices and microphone. Speak and check the live microphone meter before you play.
4. **Save a replay.** Once the library shows **Running**, press **Ctrl + Shift + F8** or click **Save clip**. Change the shortcut under **Hotkeys**. Use **Folder** to find the original MP4.

> **Using SteelSeries Sonar?** Route your apps to different Sonar channels first. For example, send VALORANT to Gaming, Discord to Chat and Spotify to Media. In Clipify, add those outputs and the Sonar microphone individually. Keep Sonar routing active and disable any system mix that captures the same audio twice.

## Clipify Mixer

> **Clipify Mixer is optional.** Check your microphone and playback devices and make a short test clip before streaming. You can use Clipify without the mixer.

Accept the mixer prompt or open **Settings → Audio Tracks → Install Mixer**. You can decline and keep your current audio setup. The optional mixer uses [Synchronous Audio Router 0.14.0](https://github.com/eiz/SynchronousAudioRouter/releases/tag/v0.14.0). Save your replay before starting setup.

1. Under **Devices**, choose your headset and physical microphone. Routing starts automatically when both are ready.
2. Open **Apps** to change a channel or use **Add app** for a custom executable.
3. Check **Gaming**, **Chat**, **Media** and **Microphone** under **Audio Tracks**. Setup assigns them once and restarts capture.
4. Set Discord to **Auto** or **Chat** under **Mixer → Apps**. In Discord → Voice & Video, explicitly select **Clipify (Chat)** for output and **Clipify (Microphone)** for input. Check your stream with a listener.

**Windows playback defaults** · When Mixer routing is ready, Gaming becomes the normal Windows output and Chat becomes the communications output. This can include desktop notifications in your clips. Your Windows microphone stays unchanged. Apps pinned to a headset can still bypass Mixer. To opt out, clear **Use Gaming and Chat as defaults** under **Mixer → Devices**. Pausing routing or quitting Mixer normally restores the previous outputs if still connected and unchanged.

If Steam Streaming Speakers takes over, Mixer can restore Gaming and Chat. Turn off recovery in **Devices** for Steam Remote Play. For live monitoring, use Mixer. Clipify no longer plays a second personal mix from the recorder.

**Headset channels** · Auto matches stereo, 5.1 or 7.1 playback. You can override the layout under **Devices**. Changing layouts reconnects the virtual devices. If a call loses sound, reselect Chat in the calling app. To troubleshoot, use **Save audio report** in Devices.

**Discord video relay** and **Echo Guard** are enabled by default under **Mixer → Devices**. The relay uses **Clipify (Video)** internally for Discord desktop attachments and other playback. Leave that endpoint unassigned in Discord and your recording tracks. The audio goes to **Media**. Mixer checks for both Chat playback and an active Discord input session before switching routes. The relay can stay on standby in calls without an active input. Discord, PTB and Canary are supported.

Closing the Mixer window keeps routing active. Use its tray icon to reopen it or quit. If you previously used Aux or Stream Mix, choose another source in your apps or OBS.

## Trim, mix and share

![Clipify editor with a selected 35-second range and separate Media, Gaming, Chat and Microphone controls](assets/screenshots/editor.png)

- **Trim** with **Mark in** and **Mark out** in half-second steps. Start playback inside the selection to stop at the end marker. Click beyond it to review the rest of the clip.
- **Mix** each track with its own volume slider. Use **M** to mute a track or **S** to hear it alone. For example, mute music while keeping game audio and voice chat.
- **Save selection** remembers the trim without cutting the original. **Export & share** creates a temporary MP4. Drag the finished preview into Discord to share the MP4. Copy the export somewhere permanent if you want to keep it.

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

## Updating to 4.0.0

**From 3.5.6** · Leave Mixer running during the in-app update to reopen both apps. Save your replay before installing. Audio will pause briefly.

> **From 3.5.2 with Mixer running** · Quit Mixer from its tray menu before this upgrade. The 3.5.3 in-app updater closes both apps automatically.

**Clipify Native is now Clipify.** Your settings and library stay in place. The installer and existing folders still use the Native name for compatibility.

- **From 3.x**, open **Settings → System → Check for updates**. Download the update, save your replay and choose **Install and restart**. Approve the Windows prompt if shown. Automatic checks run at startup and every six hours by default.
- **From 2.x**, save your replay, quit the tray app and run the Windows MSI once. The installer replaces earlier MSI installations. Portable copies remain separate.
- **Manual downloads** only need the Setup EXE. Quit both apps first. The in-app updater uses the accompanying signature file to verify the version and installer before running it.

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
