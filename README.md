<p align="center">
  <img src="assets/certificated-ai-sloop-tiny.png" alt="Certificated AI Slop" width="650">
</p>

# Clipify

Press **Ctrl + Shift + F8** to save a replay or click **Record** to capture a full session. Clipify saves MP4s on your Windows PC. You can edit game sound, chat, music and your mic separately.

**[Download Clipify 4.0.2 for Windows x64](https://github.com/muheyyy/Clipify/releases/download/v4.0.2/Clipify-Setup-4.0.2-x64.exe)** · [Release notes](https://github.com/muheyyy/Clipify/releases/tag/v4.0.2) · [Changelog](CHANGELOG.md)

![Clipify library with replay status, Save clip and Record buttons, searchable gameplay clips and favorites](assets/screenshots/clips.png)

## Save your first clip

1. Run the setup EXE and open Clipify. Windows may show **Unknown publisher** because the installer is unsigned.
2. In **Settings → Capture**, choose a monitor and a replay length from **5 seconds to 10 minutes**.
3. In **Audio Tracks**, add your speakers or headset and your mic. Speak to check the meter.
4. When you see **Running**, press **Ctrl + Shift + F8** or click **Save clip**. Click **Folder** to find the MP4.

You can change the shortcut in **Hotkeys** and the confirmation sound in **Capture**.

## Clipify Mixer

Want to mute music in a clip without losing voice chat? The optional Mixer puts **Gaming**, **Chat**, **Media** and **Microphone** on separate tracks.

![Clipify Mixer 4.0.0 with Discord on Chat, Spotify on Media and separate Gaming and Microphone controls](assets/screenshots/mixer.png)

1. Save your replay, then open **Settings → Audio Tracks → Install Mixer**. Setup uses [Synchronous Audio Router](https://github.com/eiz/SynchronousAudioRouter/releases/tag/v0.14.0) and restarts capture.
2. In **Mixer → Devices**, pick your headset and physical mic. Routing starts automatically. Clipify sets up the four tracks once.
3. In **Apps**, choose where each app goes. For example, send Spotify to **Media** and Discord to **Chat**.

**Checking your audio?** Open **Mixer → Apps → Detect EXEs** during a call to see which output each app uses. Echo Guard shows **Active** when it mutes a matching headset session.

**Using Discord?** In **Voice & Video**, set output to **Clipify (Chat)** and input to **Clipify (Microphone)**. Leave **Clipify (Video)** unassigned. Mixer uses it to send Discord videos to Media during calls.

<details>
<summary>Windows defaults, surround sound and Sonar</summary>

- Mixer sets **Gaming** as the default output and **Chat** for calls. Your Windows mic stays the same. Notifications may appear in clips. Apps set directly to your headset can bypass Mixer.
- Closing Mixer keeps audio running. Quit from the tray to restore your previous outputs if still available. You can also turn off Windows defaults in **Devices**.
- **Auto** matches stereo, 5.1 or 7.1. Changing channels reconnects devices. If a call goes quiet, reselect Chat in Discord.
- **Echo Guard** and **Discord video relay** are on by default. The relay waits for active Discord input and Chat playback. For Steam Remote Play, turn off Steam playback recovery in **Devices**.
- **Using SteelSeries Sonar instead?** Keep Sonar running and add its individual outputs and mic in **Audio Tracks**. Skip the combined mix to avoid recording the same sound twice.

</details>

## Trim, mix and share

Use the arrows beside the video to move between clips in your current library order.

![Clipify timeline with animated audio meters for Chat, Gaming, Media and Microphone](assets/screenshots/editor-tracks.gif)

1. Set **Mark in** and **Mark out** in half-second steps. Click **Save selection** to keep the trim without changing the original.
2. Watch the meters as you play the clip. Adjust each track, press **M** to mute it or **S** to hear it alone.
3. Click **Export & share**. Choose **Original** or aim for **10 MB**, **50 MB** or **100 MB**. The final size may vary.

![Export clip dialog previewing a 16-second selection with the 50 MB target selected](assets/screenshots/export.png)

Click **Create MP4**, then drag the preview into Discord. **Exports are temporary.** Copy the MP4 to another folder if you want to keep it.

## Recording quality and appearance

| Quality | Appearance |
| --- | --- |
| [![Quality settings showing 1080p, 60 fps, H.264 and the NVIDIA encoder](assets/screenshots/quality.png)](assets/screenshots/quality.png) | [![Appearance settings showing Slate with orange accents and five other themes](assets/screenshots/appearance.png)](assets/screenshots/appearance.png) |
| Choose a preset or set your own bitrate, resolution and frame rate up to 120 fps. H.264 works on more devices. HEVC can save space. | Pick one of six themes and adjust colors, spacing, corners and thumbnail size. |

**VALORANT** uses **Quality → Stretch to screen** by default to fill a 16:9 clip. Turn it off to keep the original proportions. Save your replay before changing quality because capture restarts.

## Background recording

Installing or upgrading to 4.0.2 turns on **Start with Windows**, even if you previously turned it off. You can turn it off again in **Settings → System**. Closing to the tray is a separate setting.

**Smart Idle** pauses replays when you lock Windows or after 30 minutes of inactivity. Playback, fullscreen apps and controller input can keep it awake. Pausing clears the unsaved replay. Full recordings keep running.

## Updating to 4.0.2

Save your replay, then go to **Settings → System → Check for updates**. Download the update and choose **Install and restart**.

- **On 4.0.1, 4.0.0 or 3.5.6**, leave Mixer running so both apps reopen. Audio will pause briefly.
- **On 3.5.2**, quit Mixer from the tray first.
- **Installing manually?** Quit both apps and run the setup EXE. For 2.x MSI installs, use the Windows MSI once.

<details>
<summary>Older versions and Linux</summary>

Clipify Native is now Clipify. Existing folders still use the old name. If you used Aux or Stream Mix, choose another source in your apps or OBS.

[Linux x86_64 community package](https://github.com/muheyyy/Clipify/releases/download/v3.0.5/clipify-native-3.0.5-linux-x86_64.tar.gz) · [Linux source](https://github.com/muheyyy/Clipify/releases/download/v3.0.5/clipify-native-3.0.4-linux-source.tar.gz) · Bundled with 3.0.5, built from 3.0.4.

</details>

## Troubleshooting

| Problem | What to check |
| --- | --- |
| A shortcut does nothing | Choose an unused combination in **Settings → Hotkeys**. |
| Capture stopped after a display change | Clipify tries to reconnect automatically. Wait for **Running** and allow the replay buffer to refill. |
| Clips seem to be missing | Click **Folder** in the library. New installations normally use `%USERPROFILE%\Videos\Clipify Native`. |
| An update or recording failed | Check `update.log` or `native.log` in `%LOCALAPPDATA%\Clipify Native`. Remove personal paths before sharing logs in a [bug report](https://github.com/muheyyy/Clipify/issues/new). |

<details>
<summary>Developer guide</summary>

### Build and test

Use the Windows x64 Rust MSVC toolchain with Visual Studio C++ Build Tools and the Windows SDK. Set the RC environment variable to the path of rc.exe for a nonstandard SDK installation.

```powershell
cargo build --locked --release
cargo test --locked --release --bin clipify-native
cargo test --locked --release --bin clipify-native --features headless-sim automatic_restart
```

The executable is written to `target/release/clipify-native.exe`. The simulation checks recording recovery without capturing the desktop. Some hardware and file tests are ignored by default.

### Memory diagnostics

**Settings → System** shows the app working set and the part occupied by replay packets. Expect memory to grow until the replay fills. The rest includes the capture pipeline, interface, editor and Windows libraries.

Developers can run the optional memory probe from a Windows terminal. It keeps recordings in memory and does not save clips. The default probe runs four video-only cycles. Pass `--stress` for twenty quick cycles or `--full` for a three-minute test with the audio tracks from local settings, including the microphone if configured.

```powershell
cargo run --locked --release --example memory_probe
```

</details>

## License

[MIT license](LICENSE) · Font licenses for [Inter](assets/fonts/Inter-OFL.txt) and [Lato](assets/fonts/OFL.txt)
