use super::*;
const LABELS: [&str; 5] = ["Gaming", "Chat", "Media", "Aux", "Microphone"];
fn tint(i: usize) -> Color32 {
    rgb(COLORS.get(i).copied().unwrap_or(ORANGE))
}
fn app_icon(ctx: &Context, pid: u32) -> Option<TextureHandle> {
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        Graphics::Gdi::*,
        System::Threading::*,
        UI::{Shell::*, WindowsAndMessaging::*},
    };
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let mut path = [0u16; 1024];
        let mut len = 1023;
        let ok = QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut len);
        CloseHandle(process);
        if ok == 0 {
            return None;
        }
        let mut file: SHFILEINFOW = std::mem::zeroed();
        if SHGetFileInfoW(
            path.as_ptr(),
            0,
            &mut file,
            std::mem::size_of_val(&file) as u32,
            SHGFI_ICON | SHGFI_SMALLICON,
        ) == 0
        {
            return None;
        }
        let mut info: ICONINFO = std::mem::zeroed();
        let ok = GetIconInfo(file.hIcon, &mut info);
        DestroyIcon(file.hIcon);
        if ok == 0 {
            return None;
        }
        let mut bmp: BITMAP = std::mem::zeroed();
        let mut image = None;
        if !info.hbmColor.is_null()
            && GetObjectW(
                info.hbmColor,
                std::mem::size_of_val(&bmp) as i32,
                (&mut bmp as *mut BITMAP).cast(),
            ) != 0
        {
            let (w, h) = (bmp.bmWidth, bmp.bmHeight);
            if (1..=128).contains(&w) && (1..=128).contains(&h) {
                let mut data = vec![0u8; (w * h * 4) as usize];
                let mut bi: BITMAPINFO = std::mem::zeroed();
                bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
                bi.bmiHeader.biWidth = w;
                bi.bmiHeader.biHeight = -h;
                bi.bmiHeader.biPlanes = 1;
                bi.bmiHeader.biBitCount = 32;
                let dc = CreateCompatibleDC(std::ptr::null_mut());
                if !dc.is_null() {
                    if GetDIBits(
                        dc,
                        info.hbmColor,
                        0,
                        h as u32,
                        data.as_mut_ptr().cast(),
                        &mut bi,
                        DIB_RGB_COLORS,
                    ) == h
                        && data.chunks_exact(4).any(|p| p[3] != 0)
                    {
                        for p in data.chunks_exact_mut(4) {
                            p.swap(0, 2);
                        }
                        image = Some(ColorImage::from_rgba_unmultiplied(
                            [w as usize, h as usize],
                            &data,
                        ));
                    }
                    DeleteDC(dc);
                }
            }
        }
        for b in [info.hbmColor, info.hbmMask] {
            if !b.is_null() {
                DeleteObject(b);
            }
        }
        image.map(|im| ctx.load_texture(format!("app-{pid}"), im, TextureOptions::LINEAR))
    }
}
fn meter(ui: &mut Ui, level: f32, col: Color32) {
    ui.add(ProgressBar::new(level).desired_height(8.).fill(col));
}
fn fader(ui: &mut Ui, value: &mut i32, min: i32, max: i32, level: f32, col: Color32) {
    let (r, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), 235.), Sense::click_and_drag());
    let y = r.bottom() - 14.;
    let h = r.height() - 28.;
    let x = r.center().x - 6.;
    if let Some(at) = response.interact_pointer_pos() {
        *value = min + (((y - at.y) / h).clamp(0., 1.) * (max - min) as f32).round() as i32;
    }
    if response.double_clicked() {
        *value = if min == 0 { 75 } else { 0 };
    }
    let p = ui.painter();
    for k in 0..=10 {
        let cy = y - h * k as f32 / 10.;
        p.line_segment(
            [pos2(x - 30., cy), pos2(x - 21., cy)],
            Stroke::new(1_f32, themes::volume_rail(themes::current(ui))),
        );
        if k % 2 == 0 {
            p.text(
                pos2(x - 36., cy),
                Align2::RIGHT_CENTER,
                format!("{}", min + (max - min) * k / 10),
                FontId::proportional(11.),
                settings::muted(ui),
            );
        }
    }
    for k in 0..35 {
        let cy = y - h * (k as f32 + 0.5) / 35.;
        let c = if level * 35. <= k as f32 {
            settings::surface(ui).lerp_to_gamma(themes::volume_rail(themes::current(ui)), 0.36)
        } else if k > 32 {
            rgb(0xff6262)
        } else {
            col
        };
        p.rect_filled(
            Rect::from_center_size(pos2(x + 34., cy), vec2(12., 4.)),
            1,
            c,
        );
    }
    let top = y - h * (((*value - min) as f32) / (max - min) as f32).clamp(0., 1.);
    for (a, c) in [
        (y - h, themes::volume_rail(themes::current(ui))),
        (top, col),
    ] {
        p.rect_filled(
            Rect::from_min_max(pos2(x - 4., a), pos2(x + 4., y + 3.)),
            4,
            c,
        );
    }
    let center = pos2(x, top);
    p.rect_filled(
        Rect::from_center_size(center, vec2(33., 24.)),
        6,
        ui.visuals().strong_text_color(),
    );
    p.rect_filled(
        Rect::from_center_size(center, vec2(23., 3.)),
        1,
        settings::surface(ui).lerp_to_gamma(themes::volume_rail(themes::current(ui)), 0.36),
    );
    response.on_hover_text("Drag to adjust · Double-click to reset");
}
pub(super) fn meter_level(peak: u32, previous: f32) -> f32 {
    (1. + (peak as f32 / 10000.).log10() / 3.)
        .clamp(0., 1.)
        .max(previous - 0.08)
}
#[cfg(test)]
pub(super) fn verify_media_meter(peak: u32) {
    let level = meter_level(peak, 0.);
    assert!(level > 0.0);
    let ctx = Context::default();
    let rendered = ctx.run(RawInput::default(), |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            let mut value = 75;
            fader(ui, &mut value, 0, 100, level, tint(2));
        });
    });
    let bars = rendered
        .shapes
        .iter()
        .filter(|s| matches!(&s.shape,Shape::Rect(r) if r.fill==tint(2)&&r.rect.width()==12.))
        .count();
    println!("Media peak {peak}, {} lit meter segments", bars);
    assert!(bars > 0);
}
impl Preview {
    pub(super) fn meters(&mut self) {
        let v = &self.voice;
        for i in 0..7 {
            let n = match i {
                4 => v.signal.swap(0, Relaxed),
                5 => v.raw.swap(0, Relaxed),
                6 => v.stream_peak.swap(0, Relaxed),
                _ => self
                    .host
                    .as_ref()
                    .map_or(0, |(c, ..)| c.peak[i].swap(0, Relaxed)),
            };
            self.levels[i] = meter_level(n, self.levels[i]);
        }
    }
    pub(super) fn navigation(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            for (i, s) in ["Mixer", "Microphone", "Apps", "Stream mix", "Devices"]
                .iter()
                .enumerate()
            {
                let mut title = RichText::new(*s).size(15.).strong();
                if self.panel == i {
                    title = title.color(contrast_ink(ui.visuals().selection.bg_fill));
                }
                if ui.selectable_label(self.panel == i, title).clicked() {
                    self.panel = i;
                }
            }
        });
        ui.separator();
    }
    pub(super) fn page(&mut self, ui: &mut Ui) {
        if self.panel != 4 && !self.message.is_empty() && self.host.is_some() {
            ui.colored_label(readable(ui, rgb(ORANGE)), &self.message);
        }
        match self.panel {
            0 if self.host.is_some() => self.strips(ui),
            1 => self.mic_page(ui),
            2 => self.apps(ui),
            3 => self.stream_page(ui),
            _ => {
                self.driver(ui);
                if self.host.is_none() {
                    self.channels(ui);
                }
            }
        }
    }
    fn strips(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            note(ui, "LISTENING ON");
            ui.label(&self.output);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Manage apps").clicked() {
                    self.filter.clear();
                    self.panel = 2;
                }
                note(ui, "Click an app to change its channel");
            });
        });
        ui.columns(5, |cols| {
            for (i, column) in cols.iter_mut().enumerate() {
                let color = readable(column, tint(i));
                card(column, |ui| {
                    ui.set_min_height(478.);
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new(LABELS[i])
                                .family(heading_family())
                                .size(19.)
                                .color(color),
                        );
                        let mut gain = if i == 4 {
                            self.processing.gain
                        } else {
                            self.volumes[i] as i32
                        };
                        ui.label(
                            RichText::new(if i == 4 {
                                format!("{gain:+} dB")
                            } else {
                                format!("{gain}%")
                            })
                            .size(16.),
                        );
                        let (min, max) = if i == 4 { (-20, 20) } else { (0, 100) };
                        fader(ui, &mut gain, min, max, self.levels[i], color);
                        if i == 4 {
                            self.processing.gain = gain;
                        } else {
                            self.volumes[i] = gain as u32;
                        }
                        let muted = if i == 4 {
                            self.voice.mute.load(Relaxed)
                        } else {
                            self.muted[i]
                        };
                        if ui
                            .add_sized(
                                [ui.available_width(), 32.],
                                Button::new(if muted { "Unmute" } else { "Mute" }).fill(if muted {
                                    settings::surface(ui).lerp_to_gamma(rgb(0xef435c), 0.35)
                                } else {
                                    settings::surface(ui)
                                        .lerp_to_gamma(ui.visuals().text_color(), 0.10)
                                }),
                            )
                            .clicked()
                        {
                            if i == 4 {
                                self.voice.mute.store(!muted, Relaxed);
                                self.voice.test.store(0, Relaxed);
                            } else {
                                self.muted[i] = !muted;
                            }
                        }
                    });
                    ui.separator();
                    if i == 4 {
                        note(
                            ui,
                            if self.voice.connected.load(Relaxed) {
                                "INPUT CONNECTED"
                            } else {
                                "CHECK INPUT"
                            },
                        );
                        ui.add(Label::new(&self.processing.input).truncate())
                            .on_hover_text(&self.processing.input);
                        if ui.button("Effects & test").clicked() {
                            self.panel = 1;
                        }
                    } else {
                        let mut count = 0;
                        for a in &self.snapshot.apps {
                            if category(&a.exe, &self.plan.rules) != Some(i) {
                                continue;
                            }
                            if count == 0 {
                                note(ui, "ASSIGNED APPS");
                            }
                            count += 1;
                            let tex = self
                                .icons
                                .entry(a.exe.clone())
                                .or_insert_with(|| app_icon(ui.ctx(), a.pid));
                            ui.horizontal(|ui| {
                                if let Some(t) = tex {
                                    ui.image((t.id(), vec2(18., 18.)));
                                } else {
                                    ui.colored_label(color, "●");
                                }
                                let title = a.exe.trim_end_matches(".exe");
                                if ui
                                    .add(Button::new(title).truncate())
                                    .on_hover_text(
                                        self.snapshot
                                            .status
                                            .get(&a.exe)
                                            .map(String::as_str)
                                            .unwrap_or("Change route"),
                                    )
                                    .clicked()
                                {
                                    self.filter = a.exe.clone();
                                    self.panel = 2;
                                }
                            });
                        }
                        if count == 0 {
                            note(ui, "No apps assigned");
                        }
                    }
                });
            }
        });
        note(ui,"Faders control your headphones. Stream levels are independent. Microphone gain and mute apply to both virtual inputs.");
    }

    fn mic_page(&mut self, ui: &mut Ui) {
        let v = &self.voice;
        let active = self.host.is_some() && v.connected.load(Relaxed);
        card(ui, |ui| {
            ui.heading("Clipify Microphone");
            note(ui,"Choose your physical mic here. In Discord, select Clipify Microphone as the input and turn off extra noise suppression for the first test.");
            ui.horizontal(|ui| {
                ComboBox::from_id_salt("physical-mic")
                    .width(420.)
                    .truncate()
                    .selected_text(if self.processing.input.is_empty() {
                        "Choose an input"
                    } else {
                        &self.processing.input
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut self.processing.input,
                            String::new(),
                            "Disconnect microphone",
                        );
                        for device in &self.snapshot.inputs {
                            if !device.name.to_lowercase().contains("clipify") {
                                ui.selectable_value(
                                    &mut self.processing.input,
                                    device.name.clone(),
                                    &device.name,
                                );
                            }
                        }
                    });
                let mute = v.mute.load(Relaxed);
                if ui
                    .button(if mute {
                        "Unmute microphone"
                    } else {
                        "Mute microphone"
                    })
                    .clicked()
                {
                    v.mute.store(!mute, Relaxed);
                    v.test.store(0, Relaxed);
                }
            });
            if self.host.is_none() {
                note(
                    ui,
                    "Start the outputs under Devices to enable the microphone.",
                );
            } else if !active {
                ui.colored_label(readable(ui, rgb(ORANGE)), v.error.lock().as_str());
            }
            ui.columns(2, |cols| {
                note(&mut cols[0], "RAW INPUT");
                meter(&mut cols[0], self.levels[5], rgb(0x64acf8));
                note(&mut cols[1], "PROCESSED VOICE");
                meter(&mut cols[1], self.levels[4], tint(4));
            });
        });
        ui.columns(2,|cols|{
 card(&mut cols[0],|ui|{
 ui.heading("Voice processing");
 ui.add(Slider::new(&mut self.processing.gain,-20..=20).suffix(" dB").text("Gain"));
 ui.checkbox(&mut self.processing.denoise,"AI noise suppression");
 note(ui,"Runs locally using RNNoise. Reduces steady background noise.");
 ui.checkbox(&mut self.processing.gate,"Noise gate");
 ui.add_enabled(self.processing.gate,Slider::new(&mut self.processing.threshold,-80..=-10).suffix(" dB").text("Open threshold"));
 ui.checkbox(&mut self.processing.compress,"Compressor");
 note(ui,"Softens louder peaks so speech stays more even.");
 });
 card(&mut cols[1],|ui|{
 ui.heading("Mic test");
 note(ui,"Speak for four seconds. You’ll hear the processed recording once through your listening device. Nothing is saved to disk.");
 let phase=v.test.load(Relaxed);
 if phase==0{
 ui.add_enabled_ui(active&&!v.mute.load(Relaxed),|ui|{if action(ui,"Start mic test"){v.test.store(1,Relaxed);}});
 }else{
 ui.colored_label(readable(ui,tint(4)),if phase==3{"Playing back…"}else{"Listening…"});
 if ui.button("Cancel test").clicked(){v.test.store(0,Relaxed);}
 }
 note(ui,"The test leaves your live microphone connected. Leave calls before testing if you want privacy.");
 });
 });
    }
    fn stream_page(&mut self, ui: &mut Ui) {
        card(ui, |ui| {
            ui.heading("Clipify Stream");
            note(ui,"Select this input in OBS to capture a separate mix. For calls, use Clipify Microphone to avoid sending people their own voices.");
            let mut on = self.voice.streaming.load(Relaxed);
            ui.add_enabled_ui(self.host.is_some(), |ui| {
                if ui
                    .checkbox(&mut on, "Send audio to Clipify Stream")
                    .changed()
                {
                    self.voice.streaming.store(on, Relaxed);
                }
            });
            meter(ui, self.levels[6], tint(2));
            ui.separator();
            ui.spacing_mut().slider_width = ui.available_width() * 0.55;
            for (i, n) in LABELS.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.add_sized(
                        [140., 30.],
                        Label::new(RichText::new(*n).color(readable(ui, tint(i)))),
                    );
                    ui.add(Slider::new(&mut self.processing.sends[i], 0..=100).suffix("%"));
                });
            }
            note(ui,"Set a send to 0% to exclude it. Muting a playback channel in Mixer only silences your headphones. Stream starts off each time.");
        });
    }
}
