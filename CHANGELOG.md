# Changelog

## Clipify 4.0.3

### Updating from 4.0.2

Save your replay, finish any full recording and close the editor. **Leave Mixer running** so it reopens with Clipify. In **Settings → System**, check for updates, download 4.0.3 and choose **Install and restart**. Approve the Windows prompt if shown. Audio will pause briefly. Clipify restores your previous replay state.

Installing or upgrading to 4.0.3 turns on **Start with Windows**, even if you previously turned it off. You can switch it off again under **Settings → System**.

### Discord Rich Presence

Clipify now shows what you are clipping in your Discord status, such as **Clipping VALORANT with Clipify**, with the game's artwork and a link to Clipify. Without a detected game it says **Clipping with Clipify**. The status is on by default. Turn it off under **Settings → Discord**.

- The game stays in your status when you tab out and disappears after you close it. Clipify checks every five seconds.
- **Detected games** lists 14 supported games. Turn off any game you do not want to show by name.
- **Your games** adds other games. Pick a running program or enter its .exe, then choose a name and an optional picture link.
- **Show above games** ranks Clipify above the game's own status while you play. Discord then says “Competing in” instead of “Playing”. The game's status can still appear below it.
- **Get Clipify button** shows or hides the link to GitHub.

For a manual install, quit both apps from the tray and run **Clipify-Setup-4.0.3-x64.exe**.

## Clipify 4.0.2

### Updating from 4.0.1

Save your replay, finish any full recording and close the editor. **Leave Mixer running** so it reopens with Clipify. In **Settings → System**, check for updates, download 4.0.2 and choose **Install and restart**. Approve the Windows prompt if shown. Audio will pause briefly. Clipify restores your previous replay state.

Installing or upgrading to 4.0.2 turns on **Start with Windows**, even if you previously turned it off. You can switch it off again under **Settings → System**. **Start minimized to tray** stays separate.

### Editor

Use the arrows on either side of the video to open the previous or next clip. The arrows follow your current search, favorites filter and sort order. Clipify saves your edits before switching clips.

For a manual install, quit both apps from the tray and run **Clipify-Setup-4.0.2-x64.exe**.

## Clipify 4.0.1

### Updating from 4.0.0

Save your replay, finish any full recording and close the editor. **Leave Mixer running** if you want both apps to reopen. In **Settings → System**, check for updates, download 4.0.1 and choose **Install and restart**. Approve the Windows prompt if shown. Audio will pause briefly. Clipify restores your previous replay state.

For a manual install, quit both apps from the tray and run **Clipify-Setup-4.0.1-x64.exe**.

### What changed

- Echo Guard can now match voice and headset sessions from different processes in the same Discord installation. This helps prevent callers from hearing themselves during full-screen shares.
- Mixer recognizes Discord, Phoenix, PTB, Canary and RustCord. RustCord detection checks which app owns the WebView2 process.
- **Mixer → Apps → Detect EXEs** shows running clients and active playback devices. The scan does not record audio or change routes.
- Mixer shows when Echo Guard is active or on standby. Audio reports include client names and process IDs.

For Discord calls, select **Clipify (Chat)** as the output in Discord’s Voice & Video settings. If you still hear an echo, save an audio report from **Mixer → Devices** while the stream and call are active.

## Clipify 4.0.0

**Updating from 3.5.6**
Save your replay, finish any full recording and close the editor. Keep Mixer running if you want it to reopen. In **Settings → System**, check for updates, download 4.0.0 and choose **Install and restart**. Approve the Windows prompt if shown. Audio will pause briefly. Clipify restores the replay state and reopens Mixer if the updater closed it.

**Manual installation**
Quit Clipify and Mixer from their tray menus, then run **Clipify-Setup-4.0.0-x64.exe**. Use this method if you already have a 4.0.0 preview. The MSI and its signature are for the built-in updater.

### What's new

- **Audio Tracks and editor** show color-coded level meters with smoother movement. Check each source while recording, then use mute, solo and volume controls while editing.
- **Mixer** has clearer device selectors, channel controls, switches and a Back to Clipify shortcut. Mixer handles listening. The recorder's old Monitor and Personal mix controls have been removed to prevent double playback.
- **Discord** videos stay on their normal route outside calls. The relay checks for both Chat playback and an active Discord microphone session. A call without an active input may leave the relay on standby. Keep Discord voice output set to Clipify (Chat).
- **Playback recovery** restores Gaming and Chat if Steam Streaming Speakers takes over. Turn off recovery under Mixer → Devices if you use Steam Remote Play.
- **Export & share** shows a scene from the finished clip. Drag the preview to share the MP4.
- **Windows** notifications follow your theme and accent. Future in-app updates check that Mixer returns to the tray and retry launching it if needed.

## Clipify 3.5.6

- **Mixer (experimental)** now sets Gaming as the Windows playback default and Chat as the communications default when routing is ready. This includes desktop sounds and notifications. The Windows microphone stays unchanged. To opt out, turn off **Use Gaming and Chat as Windows defaults** under **Mixer → Devices**. Pause routing or quit Mixer normally to restore previous available outputs.
- **Discord** — Select Clipify (Chat) for voice output and Clipify (Microphone) for input. Keep Echo Guard and video relay on for shared playback. Existing app overrides are preserved.
- **Audio** — Auto matches stereo, 5.1 and 7.1 headsets. Devices also has manual layout controls and local diagnostic reports.
- **Mixer and editor** — Glossy color-coded controls and playback meters. The library refreshes on reopen and loads visible thumbnails first.
- **VALORANT** — Settings → Quality → Stretch to screen automatically fills 16:9 for narrower fullscreen resolutions. Turn it off to keep the original aspect ratio. A capture resolution change can reset the replay buffer.

**Updating from 3.5.5** — Save any replay you want to keep. Open Settings → System → Check for updates, then install and restart. For manual installation, quit Clipify and Mixer from the tray and run **Clipify-Setup-3.5.6-x64.exe**. If you already tested a 3.5.6 preview, use the manual installer to get this build.

## 3.5.5 — Live audio routing

- Mixer now checks where Windows is actually playing audio. The channel list shows active sessions, and **Apps** distinguishes live playback from idle assignments.
- If a game or media app stays on the wrong output, Mixer retries the route once. If the app still uses another device, **Apps** shows which one. Choose **Default** in the app and reopen its audio session to let Mixer route it.
- Device checks and Discord video routing continue while the Mixer window is hidden. Chat stays separate from Gaming and Media until headphone playback.

**Discord** · Keep the voice output explicitly set to **Clipify (Chat)**. Mixer leaves Discord’s split routing alone. Mixer remains experimental.

## 3.5.4 — Discord video relay

- Clipify’s editor now plays through Media when available, with Windows playback as a fallback.
- The experimental Mixer can relay Discord desktop attachments and other Discord playback to Media while calls stay on Chat. No SteelSeries Sonar installation is needed.
- Echo Guard and Discord video relay default to on. Existing opt-outs are preserved. Mixer checks the active Discord, PTB or Canary session, retries on failure and warns when it can’t find Chat audio.

**One-time setup** · In Mixer → Apps, set Discord to **Auto** or **Chat**. In Discord → Voice & Video, explicitly select **Clipify (Chat)** for output. Leave the new **Clipify (Video)** device to Mixer. It feeds the existing Media track. Check your stream with a listener before sharing.

## 3.5.3 — Mixer and Windows setup

- The experimental Mixer now has three tabs with color-coded channels, live levels and one-click app assignments.
- Choose your headset and microphone together under **Devices**. Routing starts when both are ready.
- Discord uses the Chat fader again. Select **Clipify (Chat)** for Discord output and **Clipify (Microphone)** for input. Echo Guard is on by default. Check audio with a listener before sharing your screen.
- Gaming, Chat, Media and Microphone are the four Mixer tracks. Aux and Stream Mix have been removed. Reassign any apps or OBS sources that used them. Saved clips are unchanged.
- Windows setup now requests administrator approval directly. The MSI and its signature remain available for the in-app updater.
- When upgrading from 3.5.2, quit Mixer from the tray first. The new updater handles this automatically for subsequent versions.

## 3.5.2 — Discord direct

- The setup prompt, Audio Tracks settings and mixer window now identify Clipify Mixer as experimental.

- Restore distinct Microphone and Stream labels when Windows finishes registering the mixer devices late. Custom device names stay unchanged.

- Enable Discord direct under Audio Tracks to bypass mixer playback and record Discord, PTB and Canary on the Chat track. Choose your physical headset in Discord. Adjust Discord volume there.
- In this mode the Chat recording excludes other apps and stays out of Clipify's live monitor and stream sends. Turn the option off with Mixer running to restore the virtual Chat track.

## 3.5.1 — Mixer device compatibility

- The mixer converts playback and microphone sample rates automatically. The virtual tracks and voice processing continue to run at 48 kHz.
- Mono outputs receive a downmix. On 5.1 and 7.1 devices, stereo playback uses the front left and right channels. Extra channels stay silent.
- The mixer now accepts integer PCM formats supported by the Windows audio backend.

## 3.5.0 — StreamMix

- Route games, voice chat, music and other apps to separate channels with the optional Clipify Mixer. Search by app name or select a custom executable.
- Use microphone noise suppression, a noise gate and compression. Monitor levels and keep the OBS stream mix separate from your recording tracks.
- Clipify assigns Gaming, Chat, Media, Aux and Microphone once all five devices are available. While it waits, it keeps your current tracks and identifies missing devices.
- Close the mixer window to keep routing in the tray. The mixer follows your Clipify theme and has its own icon.
- Fresh installs preselect **Start with Windows**. Upgrading keeps your existing startup preferences.

## 3.2.5 — Monitor and audio recovery

- Fall back to the recorder clock when a playback device reports an invalid timestamp. Limit silence padding to prevent excessive memory allocation at startup.

- Remember the selected display by device path or GPU connector across resolution changes. Wait for a missing pinned display instead of recording a different screen.

## 3.2.4 — Smart Idle

- Clipify Native is now called Clipify. Existing settings and clip folders stay in place.

- Smart Idle is on by default for new setups. It pauses replays on lock or after 30 minutes of inactivity. Change it in System. Full recordings continue. Pausing discards the unsaved replay.
- Fullscreen apps, media playback, audio output and controller input can keep replay capture active.
- Release replay queue capacity on stop and limit pending recorder status updates while the UI is hidden.

## 3.2.3 — Typography

- Use Inter across the interface, with four weights for descriptions, labels, controls and headings.

## 3.2.2 — Header

- Keep the Clipify icon in the Windows title bar and remove the duplicate from the toolbar.

## 3.2.1 — Settings navigation

- Move the version to the settings sidebar and remove the duplicate header text and redundant shortcuts.
- Highlight Settings on every settings page and click again to return to the previous view.

## 3.2.0 — Library and settings

- New Clipify icon, navigation rail, grouped capture controls and a Slate theme. Existing color preferences are preserved.
- Save game labels alongside trim settings even when per-game folders are disabled. Keep the recent game for 30 seconds when switching windows.

## 3.1.1 — Microphone recovery

- Use the recorder clock when a microphone supplies invalid or stale timestamps.
- Warn when microphone capture stalls and reconnect that input and its AAC encoder without restarting video.

## 3.1.0 — Clip sounds

- Choose and preview Sage, Phoenix, Waylay, Jett or Tejo under Capture.
- Highlight System on first install until the startup options have been visited.

Audio from Pixabay: [Level Up](https://pixabay.com/sound-effects/film-special-effects-level-up-289723/) and Universfield's [New Notification 07](https://pixabay.com/sound-effects/film-special-effects-new-notification-07-210334/), [New Notification 051](https://pixabay.com/sound-effects/technology-new-notification-051-494246/), [New Notification 017](https://pixabay.com/sound-effects/film-special-effects-new-notification-017-352293/).

## 3.0.9 — Capture recovery

- Fixed a lock inversion between display recovery and status updates.
- An independent watchdog checks encoded video progress. After 30 seconds of stalled capture it restarts Clipify using Desktop Duplication. Repeated startup stalls open safe mode. A forced restart loses the unsaved replay and can interrupt an ongoing recording.

## 3.0.8 — Custom clip confirmation sound

- Put a short MP3 (up to 10 seconds and 2 MiB) at `%LOCALAPPDATA%\Clipify Native\clip-saved.mp3`. Preview and clip saves use the same volume control. Remove the file to restore the built-in chime.

## 3.0.7 — Larger editor preview

- Move save and export actions into the title row and show trim times beside playback controls.
- Arrange audio tracks in two columns. Click Audio tracks to collapse the mixer and expand the video.
- Give each track its own color-matched border and highlight the solo track.
- Improve volume slider contrast in the editor and settings across all five themes.

## 3.0.6 — Display changes and startup recovery

- Show a dismissible update window and a softly pulsing red indicator when a new release is available. Keep the app logo in the Windows title bar only.

- Record full sessions from the Clips page while retaining the instant replay buffer. Capture restarts split recordings into separate MP4s.
- Show live microphone levels after gain, mute and noise suppression in Audio tracks. Handle signed 24-bit and 32-bit PCM, reconnect stalled inputs and retry failed AAC encoders with per-track errors.
- Keep the last decodable group of frames when the replay window is shorter than the keyframe interval.
- Remove the duplicate app name from the navigation bar.

- Wait for asynchronous video encoders to finish queued frames before releasing the graphics device during a restart.

- Refresh monitors and rebuild capture after display changes. Detect changes in the captured content size even when Windows keeps the old texture size.
- Open one capture backend at a time. Retry an interrupted startup with Desktop Duplication. After two interrupted starts, open visibly with recording paused. Use `--safe-mode` to request this manually.
- Log startup, monitor selection and graphics setup before encoder initialization.

## 3.0.5 — Windows encoder recovery and keyboard stability

- Prefer the capture adapter on multi-GPU systems. Retry with system-memory NV12 input if Direct3D input fails. Try H.264 if HEVC fails, then Microsoft software H.264.
- Log adapter, selected input path, setup errors and first encoded packet in `%LOCALAPPDATA%\Clipify Native\native.log`. One previous log is kept after 4 MiB.
- Ignore orphaned Windows dead-key messages that could crash the app when typing accents. Includes a local patch to winit 0.30.13 in `vendor/winit`.

## 3.0.4 — Windows startup and first-run settings

- Added optional Windows sign-in startup and a minimized-to-tray option under System.
- Fresh installs enable recording on launch, close to tray and automatic update checks. Existing preferences are preserved.
- Red dots mark Capture, Quality and Audio tracks until each section is visited.
- Fixed the Folder button opening Documents instead of the configured clip library.

## 3.0.3 — Tray and clip deletion fixes

- Handle tray clicks delivered directly by Windows, including keyboard activation and double-clicks.
- Restore the tray icon if Explorer loses it. Show a brief confirmation when the window closes to the tray.
- Fix Recycle Bin errors when clip paths contain mixed slashes. The video and its saved edits move together.

## 3.0.2 — Lower memory use

- Release Direct3D frame references after conversion and clean up graphics resources when restarting capture.
- Copy encoded video directly into the replay buffer without an intermediate allocation.
- Keep only visible thumbnail textures and the latest pending editor frame.
- Preserve decoded audio samples in pages and skip silent pages. Closing the editor cancels pending audio decoding.
- View total and replay RAM under Settings → System. Recording presets and replay duration are unchanged.

## 3.0.1 — Clipify Native

Clipify now runs as a native Rust app on Windows x64.

- Replay capture with separate audio tracks, a timeline editor and five themes.
- A tray menu, customizable save shortcut and adjustable clip confirmation sound.
- In-app update checks and signature verification for future updates.
- Fixed a watchdog bug that could clear a healthy replay buffer every ten seconds. Brief display resets no longer trigger an immediate interruption alert.
- Release GPU encoder sessions when rebuilding capture after a display change.

## 2.4.8

- Ask Windows Graphics Capture to hide its yellow recording border when permitted by Windows screenshot-border settings.

## 2.4.7 (local test build)

- Capture the selected monitor through Windows Graphics Capture when available.
- Keep Desktop Duplication as a fallback if Windows Graphics Capture stops delivering frames.
- Continue with Windows Graphics Capture if Desktop Duplication cannot start during a display mode change.

## 2.4.6

- Wait three seconds between stopping and starting capture when changing quality.
- Prevent overlapping preset changes during a restart.
- Show a fixed Running status instead of a continuously updating timer.

## 2.4.5

- Avoid a blocking Media Foundation shutdown during display recovery.
- Retry a rejected encoder configuration at 720p, then 480p, to resume recording.

## 2.4.4

- Reinitialize the Media Foundation encoder session when rebuilding capture after a display change.

## 2.4.3

- Show the recorder's normal buffering state as Recording and allow saving once frames are available.

## 2.4.2

- Save local crash and capture logs in `%LOCALAPPDATA%\\Clipify\\logs`, with an Open logs button in Settings.
- After an unclean exit, open the window with automatic recording paused so startup crash loops can be diagnosed.
- Rebuild the display capture pipeline after fullscreen or resolution changes instead of stopping the recorder on a temporary device error.
- Check GitHub releases at startup and daily, with an in-app notice when a newer version is available.

## 2.4.1

- Redesigned the clip library and Settings screens.
- Added English and German interface options, clip search, an activity label, and recording quality controls.
- Moved clip autoplay to Settings and simplified the clip toolbar.
- Added editor track colors and icons, export naming, persistent trim positions, and temporary share exports.
- Restored an existing tray window when Clipify is opened again.

## Earlier work

Clipify began as a continuation of [ClipFlow](https://github.com/jaimitus/ClipFlow). Its original license and copyright notice are retained in [LICENSE](LICENSE).

