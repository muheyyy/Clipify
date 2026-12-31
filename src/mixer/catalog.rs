use super::*;
const APPS: &[(&str, usize, &[(&str, &str)])] = &[
    (
        "Browsers",
        2,
        &[
            ("Google Chrome", "chrome.exe"),
            ("Microsoft Edge", "msedge.exe"),
            ("Mozilla Firefox", "firefox.exe"),
            ("Brave", "brave.exe"),
            ("Opera / Opera GX", "opera.exe"),
            ("Opera GX", "opera_gx.exe"),
            ("Vivaldi", "vivaldi.exe"),
            ("Zen Browser", "zen.exe"),
            ("Waterfox", "waterfox.exe"),
            ("LibreWolf", "librewolf.exe"),
        ],
    ),
    (
        "Games",
        0,
        &[
            ("VALORANT", "valorant-win64-shipping.exe"),
            ("VALORANT Launcher", "valorant.exe"),
            ("Counter-Strike 2", "cs2.exe"),
            ("League of Legends", "league of legends.exe"),
            ("Dota 2", "dota2.exe"),
            ("Minecraft Bedrock", "minecraft.windows.exe"),
            ("Fortnite", "fortniteclient-win64-shipping.exe"),
            ("Overwatch 2", "overwatch.exe"),
            ("Apex Legends", "r5apex.exe"),
            ("Raft", "raft.exe"),
            ("Rocket League", "rocketleague.exe"),
            ("Roblox", "robloxplayerbeta.exe"),
            ("Grand Theft Auto V", "gta5.exe"),
            ("Elden Ring", "eldenring.exe"),
            ("Rust", "rustclient.exe"),
            ("Detroit Become Human", "detroitbecomehuman.exe"),
            ("Call of Duty", "cod.exe"),
            ("Helldivers 2", "helldivers2.exe"),
            ("osu!", "osu!.exe"),
            ("Baldur’s Gate 3", "bg3.exe"),
            ("Cyberpunk 2077", "cyberpunk2077.exe"),
            ("Marvel Rivals", "marvel-win64-shipping.exe"),
            ("PUBG", "tslgame.exe"),
            ("Rainbow Six Siege", "rainbowsix.exe"),
        ],
    ),
    (
        "Voice Chat",
        1,
        &[
            ("Discord / Phoenix", "discord.exe"),
            ("Discord Phoenix Media", "discord_media.exe"),
            ("RustCord", "rustcord.exe"),
            ("Discord Canary", "discordcanary.exe"),
            ("Discord PTB", "discordptb.exe"),
            ("TeamSpeak", "teamspeak.exe"),
            ("TeamSpeak 3", "ts3client_win64.exe"),
            ("Microsoft Teams", "ms-teams.exe"),
            ("Zoom", "zoom.exe"),
            ("Mumble", "mumble.exe"),
            ("Skype", "skype.exe"),
            ("Slack", "slack.exe"),
        ],
    ),
    (
        "Music & video",
        2,
        &[
            ("Spotify", "spotify.exe"),
            ("VLC media player", "vlc.exe"),
            ("mpv", "mpv.exe"),
            ("Windows Media Player", "music.ui.exe"),
            ("TIDAL", "tidal.exe"),
            ("Apple Music", "applemusic.exe"),
            ("iTunes", "itunes.exe"),
            ("foobar2000", "foobar2000.exe"),
            ("Plex", "plex.exe"),
        ],
    ),
];
pub fn lookup(exe: &str) -> Option<(&'static str, usize)> {
    for (_, ch, items) in APPS {
        for &(title, file) in *items {
            if file.eq_ignore_ascii_case(exe) {
                return Some((title, *ch));
            }
        }
    }
    None
}
fn browse() -> windows::core::Result<String> {
    use windows::{
        core::w,
        Win32::{
            System::Com::*,
            UI::Shell::{Common::COMDLG_FILTERSPEC, *},
        },
    };
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let result = (|| {
            let dlg: IFileOpenDialog =
                CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            dlg.SetOptions(
                FOS_FILEMUSTEXIST | FOS_FORCEFILESYSTEM | FOS_NOCHANGEDIR | FOS_DONTADDTORECENT,
            )?;
            dlg.SetFileTypes(&[COMDLG_FILTERSPEC {
                pszName: w!("Windows applications"),
                pszSpec: w!("*.exe"),
            }])?;
            dlg.SetTitle(w!("Choose an application for routing"))?;
            dlg.Show(None)?;
            let ptr = dlg.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
            let path = ptr.to_string().unwrap_or_default();
            CoTaskMemFree(Some(ptr.0.cast()));
            Ok(PathBuf::from(path)
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_ascii_lowercase())
        })();
        CoUninitialize();
        result
    }
}
#[derive(Default)]
pub struct Library {
    pub detector: detector::Detector,
    expanded: bool,
    search: String,
    selected: String,
    channel: usize,
    picker: Option<Receiver<Result<String, String>>>,
    msg: String,
}
impl Library {
    pub fn toggle(&mut self, ui: &mut Ui) {
        let label = if self.expanded {
            "Close library"
        } else {
            "+ Add app"
        };
        if ui
            .selectable_label(self.expanded, label)
            .on_hover_text("Search the app library or browse for an executable")
            .clicked()
        {
            self.expanded = !self.expanded;
        }
    }

    pub fn show(&mut self, ui: &mut Ui, rules: &mut Rules) {
        if let Some(result) = self.picker.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.picker = None;
            self.expanded = true;
            match result {
                Ok(name) if name.ends_with(".exe") => {
                    self.selected = name;
                    self.msg.clear()
                }
                Ok(_) => self.msg = "Choose an .exe file.".into(),
                Err(e) => self.msg = e,
            }
        }
        if !self.expanded {
            return;
        }
        ui.separator();
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 4.;
            ui.horizontal(|ui| {
                ui.add(
                    TextEdit::singleline(&mut self.search)
                        .hint_text("Search name or executable")
                        .desired_width(270.),
                );
                if ui
                    .add_enabled(self.picker.is_none(), Button::new("Browse for .exe…"))
                    .clicked()
                {
                    let (tx, rx) = channel();
                    self.picker = Some(rx);
                    thread::spawn(move || {
                        let _ = tx.send(browse().map_err(|e| {
                            if e.code().0 as u32 == 0x800704c7 {
                                String::new()
                            } else {
                                e.to_string()
                            }
                        }));
                    });
                }
            });
            let q = self.search.trim().to_ascii_lowercase();
            ScrollArea::vertical()
                .id_salt("library")
                .max_height(112.)
                .show(ui, |ui| {
                    let mut found = false;
                    for &(group, ch, items) in APPS {
                        let mut matches = items
                            .iter()
                            .filter(|(title, id)| {
                                q.is_empty()
                                    || group.to_ascii_lowercase().contains(&q)
                                    || title.to_ascii_lowercase().contains(&q)
                                    || id.contains(&q)
                            })
                            .peekable();
                        if matches.peek().is_none() {
                            continue;
                        }
                        found = true;
                        ui.label(
                            RichText::new(group)
                                .color(readable(ui, rgb(COLORS[ch])))
                                .strong(),
                        );
                        ui.horizontal_wrapped(|ui| {
                            for &(title, id) in matches {
                                if ui
                                    .selectable_label(self.selected == id, title)
                                    .on_hover_text(id)
                                    .clicked()
                                {
                                    self.selected = id.into();
                                    self.channel = category(id, rules).unwrap_or(ch);
                                    self.msg.clear();
                                }
                            }
                        });
                    }
                    if !found {
                        ui.label("No match. Browse for a custom executable.");
                    }
                });
            ui.separator();
            ui.horizontal(|ui| {
                if self.selected.is_empty() {
                    ui.label("Select an app above");
                } else {
                    ui.label(
                        lookup(&self.selected)
                            .map(|p| p.0)
                            .unwrap_or(&self.selected),
                    )
                    .on_hover_text(&self.selected);
                    ComboBox::from_id_salt("library-dest")
                        .selected_text(NAMES[self.channel])
                        .show_ui(ui, |ui| {
                            for (i, n) in NAMES.iter().enumerate() {
                                ui.selectable_value(&mut self.channel, i, *n);
                            }
                        });
                    if action(ui, "Assign") {
                        rules.overrides.insert(self.selected.clone(), self.channel);
                        self.msg = format!("{} → {}", self.selected, NAMES[self.channel]);
                    }
                }
                if !self.msg.is_empty() {
                    note(ui, &self.msg);
                }
            });
        });
        ui.separator();
    }
}
#[test]
fn catalog_is_data_only() {
    let mut seen = HashSet::new();
    for &(_, i, items) in APPS {
        for &(title, id) in items {
            assert!(!id.contains(['/', ':', '\\']) && id.ends_with(".exe") && seen.insert(id));
            assert_eq!(lookup(&id.to_ascii_uppercase()), Some((title, i)));
        }
    }
}
