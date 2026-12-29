use super::setup::LABELS;
use super::*;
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
        *value = if min == 0 { 100 } else { 0 };
    }
    response.on_hover_text(if min == 0 {
        "Double-click for 100% (original level)"
    } else {
        "Double-click for 0 dB"
    });
    let p = ui.painter();
    for k in 0..=4 {
        let cy = y - h * k as f32 / 4.;
        p.line_segment(
            [pos2(x - 30., cy), pos2(x - 21., cy)],
            Stroke::new(1_f32, themes::volume_rail(themes::current(ui))),
        );
        {
            p.text(
                pos2(x - 36., cy),
                Align2::RIGHT_CENTER,
                format!("{}", min + (max - min) * k / 4),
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
    let knob = Rect::from_center_size(center, vec2(44., 24.));
    p.rect_filled(knob.translate(vec2(0., 3.)).expand(1.), 7, Color32::from_black_alpha(65));
    p.rect_filled(knob, 7, rgb(0xb1bbcf));
    p.rect_filled(knob.shrink(1.), 6, rgb(0xe3e8f4));
    for n in 0..10 {
        let cy = top - 10. + n as f32;
        let width = if n < 2 { 17. } else { 20. };
        p.hline(x-width..=x+width,cy,Stroke::new(1_f32,Color32::WHITE.lerp_to_gamma(rgb(0xb2bed3),n as f32/10.)));
        p.hline(x-width..=x+width,2.*top-cy,Stroke::new(1_f32,rgb(0x9ca9be).lerp_to_gamma(rgb(0xe3e8f4),n as f32/10.)));
    }
    p.hline(x-21. ..=x+21., top, Stroke::new(1.5_f32, rgb(0x647189)));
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
        for i in 0..5 {
            let n = match i {
                3 => v.signal.swap(0, Relaxed),
                4 => v.raw.swap(0, Relaxed),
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
            let (r, _) = ui.allocate_exact_size(Vec2::splat(32.), Sense::hover());
            icon(ui, r.center(), 32.);
            ui.label(
                RichText::new("Clipify Mixer")
                    .family(heading_family())
                    .size(21.),
            );
            ui.label(
                RichText::new("Experimental")
                    .size(12.)
                    .color(readable(ui, tint(3))),
            );
        });
        ui.separator();
        ui.horizontal(|ui| {
            for (i, title) in ["Mixer", "Devices", "Apps"].iter().enumerate() {
                let selected = self.panel == i;
                let (r, response) = ui.allocate_exact_size(vec2(112., 38.), Sense::click());
                if response.clicked() {
                    self.panel = i;
                }
                let accent = readable(ui, ui.visuals().selection.bg_fill);
                let ink = if selected {
                    accent
                } else if response.hovered() {
                    ui.visuals().strong_text_color()
                } else {
                    settings::muted(ui)
                };
                let p = ui.painter();
                if selected || response.hovered() {
                    p.rect_filled(
                        r,
                        10,
                        settings::surface(ui)
                            .lerp_to_gamma(ink, if selected { 0.16 } else { 0.06 }),
                    );
                }
                if selected {
                    p.rect_filled(
                        Rect::from_center_size(r.center_bottom() - vec2(0., 1.), vec2(46., 2.)),
                        1,
                        accent,
                    );
                }
                let o = r.left_center() + vec2(20., 0.);
                let stroke = Stroke::new(1.6_f32, ink);
                match i {
                    0 => {
                        for (x, y) in [(-6., -3.), (0., 3.), (6., -1.)] {
                            p.line_segment([o + vec2(x, -7.), o + vec2(x, 7.)], stroke);
                            p.circle_filled(o + vec2(x, y), 2.3, ink);
                        }
                    }
                    1 => {
                        p.circle_stroke(o, 6., stroke);
                        p.rect_filled(
                            Rect::from_center_size(o + vec2(0., 4.), vec2(10., 7.)),
                            0,
                            if selected || response.hovered() {
                                settings::surface(ui)
                                    .lerp_to_gamma(ink, if selected { 0.16 } else { 0.06 })
                            } else {
                                ui.visuals().panel_fill
                            },
                        );
                        for x in [-6., 6.] {
                            p.rect_filled(
                                Rect::from_center_size(o + vec2(x, 4.), vec2(4., 8.)),
                                2,
                                ink,
                            );
                        }
                    }
                    _ => {
                        for x in [-4., 4.] {
                            for y in [-4., 4.] {
                                p.rect_stroke(
                                    Rect::from_center_size(o + vec2(x, y), vec2(6., 6.)),
                                    2,
                                    stroke,
                                    StrokeKind::Inside,
                                );
                            }
                        }
                    }
                }
                p.text(
                    r.left_center() + vec2(37., 0.),
                    Align2::LEFT_CENTER,
                    *title,
                    FontId::proportional(15.),
                    ink,
                );
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let enabled = self.plan.active || (self.host.is_some() && self.ready
                    && !self.resume_routes && self.snapshot.available && self.device_status.is_empty());
                let mut active = self.plan.active;
                ui.add_enabled_ui(enabled, |ui| settings::switch(ui, &mut active))
                    .response.on_hover_text("Toggle automatic app routing. Turning it off restores previous app outputs.");
                if active != self.plan.active {
                    self.plan.active = active;
                    self.resume_routes = false;
                }
                let (status, color) = if self.plan.active {
                    ("Routing on", tint(2))
                } else if self.installing.is_some() {
                    ("Installing", tint(1))
                } else if self.host.is_none() {
                    ("Setup", tint(3))
                } else if self.resume_routes && self.processing.input.is_empty() {
                    ("Select mic", tint(3))
                } else if self.resume_routes && self.ready && !self.voice.connected.load(Relaxed) {
                    ("Check mic", tint(3))
                } else if self.resume_routes {
                    ("Connecting", tint(1))
                } else {
                    ("Paused", tint(3))
                };
                ui.label(RichText::new(status).color(readable(ui, color)).size(13.));
                let (r, _) = ui.allocate_exact_size(vec2(8., 8.), Sense::hover());
                ui.painter().circle_filled(r.center(), 4., color);
            });
        });
        ui.add_space(9.);
        ui.separator();
        ui.add_space(9.);
    }
    pub(super) fn page(&mut self, ui: &mut Ui) {
        if self.panel != 1 && !self.message.is_empty() && self.host.is_some() {
            note(ui, &self.message);
        }
        match self.panel {
            0 if self.host.is_some() => self.strips(ui),
            0 if self.auto_open => {
                ui.spinner();
                note(ui, "Connecting devices…");
            }
            0 => {
                card(ui, |ui| {
                    ui.heading("Connect your audio");
                    if action(ui, "Go to Devices") {
                        self.panel = 1;
                    }
                });
            }
            2 => self.apps(ui),
            _ => {
                self.audio_reports(ui);
                self.driver(ui);
                if self.snapshot.driver {
                    self.mic_page(ui);
                    self.echo_guard(ui);
                }
                if self.host.is_none() {
                    ui.collapsing("Advanced · Use existing outputs", |ui| {
                        self.channels(ui);
                        let valid = self.snapshot.available
                            && self
                                .plan
                                .rules
                                .outputs
                                .iter()
                                .any(|id| self.snapshot.outputs.iter().any(|d| d.id == *id));
                        ui.horizontal(|ui| {
                            if ui.button("Match Sonar outputs").clicked() {
                                for (i, label) in NAMES.iter().enumerate() {
                                    if let Some(d) = self.snapshot.outputs.iter().find(|d| {
                                        let s = d.name.to_lowercase();
                                        s.contains("sonar") && s.contains(&label.to_lowercase())
                                    }) {
                                        self.plan.rules.outputs[i] = d.id.clone();
                                    }
                                }
                            }
                            if ui
                                .add_enabled(
                                    valid && !self.plan.active,
                                    Button::new("Apply routes"),
                                )
                                .clicked()
                            {
                                self.confirm_routes = true;
                            }
                        });
                    });
                } else if !self.plan.active {
                    ui.collapsing("Advanced", |ui| {
                        if ui.button("Stop outputs").clicked() {
                            self.stop_host();
                            self.plan.rules.outputs = self.last.clone();
                            self.message.clear();
                        }
                    });
                }
            }
        }
    }
    fn strips(&mut self, ui: &mut Ui) {
        let format = self
            .host
            .as_ref()
            .map(|(c, ..)| (c.rate.load(Relaxed), c.channels.load(Relaxed)));
        let accent = ui.visuals().selection.bg_fill;
        gallery::channel_card(ui, accent, true, false, |ui| {
            ui.columns(2, |cols| {
                for (idx, (title, name)) in [("Output", &self.output), ("Input", &self.processing.input)].into_iter().enumerate() {
                    let col = &mut cols[idx];
                    let (r, action) = col.allocate_exact_size(vec2(col.available_width(), 60.), Sense::click());
                    if action.clicked() { self.panel = 1; }
                    let ink = if action.hovered() { readable(col,accent) } else { settings::muted(col) };
                    let pos = r.left_center()+vec2(23.,0.);
                    let p = col.painter();
                    p.rect_filled(Rect::from_center_size(pos,Vec2::splat(35.)),10,ink.gamma_multiply(0.10));
                    settings::symbol(col, if idx==0 {3} else {9}, pos, ink);
                    let text = p.with_clip_rect(r.shrink2(vec2(32.,0.)));
                    text.text(pos+vec2(30.,-10.),Align2::LEFT_CENTER,title,FontId::proportional(12.),ink);
                    text.text(pos+vec2(30.,9.),Align2::LEFT_CENTER,if name.is_empty() {"Select device"} else {name.as_str()},FontId::new(14.,heading_family()),col.visuals().strong_text_color());
                    let tip=r.right_center()-vec2(17.,0.);
                    p.add(Shape::line(vec![tip-vec2(4.,2.),tip+vec2(0.,2.),tip+vec2(4.,-2.)],Stroke::new(1.5_f32,ink)));
                    action.on_hover_text(format!("{name} · Devices"));
                }
            });
        });
        ui.add_space(8.);
        if let Some((rate, ch)) = format {
            if rate > 0 && ch > 0 && (ch == 1 || rate < 32000) {
                ui.colored_label(readable(ui,rgb(ORANGE)), "Limited headset format. For clearer voices, select a stereo output at 44.1 or 48 kHz in Devices or Windows Sound.");
            }
        }
        ui.add_space(6.);
        ui.columns(4, |cols| {
            for (i, column) in cols.iter_mut().enumerate() {
                let color = readable(column, tint(i));
                gallery::channel_card(column, color, false, false, |ui| {
                    ui.set_min_height(410.);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.;
                        Frame::new().fill(color.gamma_multiply(0.14)).corner_radius(10).inner_margin(4).show(ui, |ui| { editor::icon(ui, i); });
                        ui.label(RichText::new(LABELS[i]).family(heading_family()).size(16.));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let muted = if i == 3 { self.voice.mute.load(Relaxed) } else { self.muted[i] };
                            if settings::tool(ui, if i==3 {9} else {3}, muted, if muted {"Unmute"} else {"Mute"}) {
                                if i == 3 {
                                    self.voice.mute.store(!muted, Relaxed);
                                    self.voice.test.store(0, Relaxed);
                                } else { self.muted[i] = !muted; }
                            }
                        });
                    });
                    ui.add_space(9.);
                    ui.vertical_centered(|ui| {
                        let mut gain = if i == 3 {
                            self.processing.gain
                        } else {
                            self.volumes[i] as i32
                        };
                        ui.label(
                            RichText::new(if i == 3 {
                                format!("{gain:+} dB")
                            } else {
                                format!("{gain}%")
                            })
                            .family(heading_family()).size(26.),
                        );
                        let (min, max) = if i == 3 { (-20, 20) } else { (0, 100) };
                        fader(ui, &mut gain, min, max, self.levels[i], color);
                        if i == 3 {
                            self.processing.gain = gain;
                        } else {
                            self.volumes[i] = gain as u32;
                        }
                    });
                    ui.separator();
                    if i == 3 {
                        note(
                            ui,
                            if self.voice.connected.load(Relaxed) {
                                "Connected"
                            } else {
                                "Check microphone"
                            },
                        );
                        if ui.add_sized([ui.available_width(),32.], Button::new("Effects & test")).clicked() {
                            self.panel = 1;
                        }
                    } else {
                        let mut count = 0;
                        for a in &self.snapshot.apps {
                            if !self.plan.active && category(&a.exe, &self.plan.rules) != Some(i) {
                                continue;
                            }
                            if self.plan.active
                                && !a.active_outputs.contains(&self.plan.rules.outputs[i])
                            {
                                continue;
                            }
                            if count == 0 {
                                note(ui, "Active apps");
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
                                let title = catalog::lookup(&a.exe.to_lowercase())
                                    .map(|p| p.0)
                                    .unwrap_or_else(|| a.exe.trim_end_matches(".exe"));
                                if ui
                                    .add_sized([ui.available_width(),32.],Button::new(title).truncate())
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
                            note(ui, "No active apps");
                        }
                    }
                });
            }
        });
        ui.add_space(10.);
        ui.horizontal(|ui| {
            let guard = self.processing.echo_guard;
            ui.colored_label(if guard {readable(ui,tint(2))} else {settings::muted(ui)}, if guard {"Discord Echo Guard on"} else {"Discord Echo Guard off"});
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if let Some((rate,ch)) = format.filter(|(r,c)| *r>0 && *c>0) {
                    let layout = match ch {2=>"Stereo".to_owned(),6=>"5.1".to_owned(),8=>"7.1".to_owned(),_=>format!("{ch} ch")};
                    note(ui, &format!("{} kHz · {layout}", rate as f32/1000.));
                }
            });
        });
    }

    fn mic_page(&mut self, ui: &mut Ui) {
        let v = &self.voice;
        let active = self.host.is_some() && v.connected.load(Relaxed);
        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.add_sized(
                    [144., 32.],
                    Label::new(RichText::new("Microphone").strong()),
                );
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
                if ui.button(if mute { "Unmute" } else { "Mute" }).clicked() {
                    v.mute.store(!mute, Relaxed);
                    v.test.store(0, Relaxed);
                }
            });
            if self.host.is_none() {
                note(
                    ui,
                    "Select a headset and mic to start routing automatically.",
                );
            } else if !active {
                ui.colored_label(readable(ui, rgb(ORANGE)), v.error.lock().as_str());
            }
            ui.columns(2, |cols| {
                note(&mut cols[0], "Input");
                meter(&mut cols[0], self.levels[4], rgb(0x64acf8));
                note(&mut cols[1], "After effects");
                meter(&mut cols[1], self.levels[3], tint(3));
            });
        });
        ui.columns(2, |cols| {
            card(&mut cols[0], |ui| {
                ui.heading("Voice effects");
                ui.add(
                    Slider::new(&mut self.processing.gain, -20..=20)
                        .suffix(" dB")
                        .text("Gain"),
                );
                ui.checkbox(&mut self.processing.denoise, "AI noise suppression");
                ui.checkbox(&mut self.processing.gate, "Noise gate");
                ui.add_enabled(
                    self.processing.gate,
                    Slider::new(&mut self.processing.threshold, -80..=-10)
                        .suffix(" dB")
                        .text("Open threshold"),
                );
                ui.checkbox(&mut self.processing.compress, "Compressor");
            });
            card(&mut cols[1], |ui| {
                ui.heading("Mic test");
                note(ui, "Speak for 4 seconds to hear your processed voice.");
                let phase = v.test.load(Relaxed);
                if phase == 0 {
                    ui.add_enabled_ui(active && !v.mute.load(Relaxed), |ui| {
                        if action(ui, "Start mic test") {
                            v.test.store(1, Relaxed);
                        }
                    });
                } else {
                    ui.colored_label(
                        readable(ui, tint(3)),
                        if phase == 3 {
                            "Playing back…"
                        } else {
                            "Listening…"
                        },
                    );
                    if ui.button("Cancel test").clicked() {
                        v.test.store(0, Relaxed);
                    }
                }
                note(ui, "Your mic stays live during calls.");
            });
        });
    }
    pub(super) fn relay_warning(&self) -> Option<String> {
        if !self.plan.active || !self.processing.discord_video || !self.processing.echo_guard {
            return None;
        }
        let (controls, ..) = self.host.as_ref()?;
        if self.voice.echo_status.load(Relaxed) == 2 {
            return Some("Echo Guard is checking devices. Video relay paused.".into());
        }
        if let Some(msg) = *controls.video.warning.lock() {
            return Some(msg.into());
        }
        if let Some(msg) = &self.snapshot.video_error {
            return Some(msg.clone());
        }
        let discord = |exe: &str| setup::DISCORD.iter().any(|d| exe.eq_ignore_ascii_case(d));
        if self.plan.video_pid == 0
            && self
                .snapshot
                .apps
                .iter()
                .any(|a| discord(&a.exe) && category(&a.exe, &self.plan.rules) == Some(1))
        {
            return Some("No active Discord audio on Chat. In a call? Select Clipify (Chat) under Discord → Voice & Video → Output Device.".into());
        }
        None
    }
    fn echo_guard(&mut self, ui: &mut Ui) {
        card(ui, |ui| {
            ui.checkbox(&mut self.processing.playback_defaults, "Use Gaming and Chat as Windows defaults");
            note(ui, "Gaming receives default audio, including notifications. Chat receives calls. Your Windows microphone stays unchanged.");
            note(ui, "Turn this off or quit Mixer to restore previous outputs. Apps with their own device selected may bypass Mixer.");
        });
        card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut self.processing.echo_guard, "Discord Echo Guard");
                note(
                    ui,
                    if !self.processing.echo_guard {
                        "Off"
                    } else if self.host.is_none() {
                        "Start mixer outputs"
                    } else {
                        match self.voice.echo_status.load(Relaxed) {
                            1 => "Active",
                            2 => "Checking devices…",
                            _ => "Waiting for Discord",
                        }
                    },
                );
            });
            ui.horizontal_wrapped(|ui| {
                ui.add_enabled(
                    self.processing.echo_guard,
                    Checkbox::new(&mut self.processing.discord_video, "Discord video relay"),
                );
                if self.processing.discord_video {
                    let active = self
                        .host
                        .as_ref()
                        .is_some_and(|(c, ..)| c.video.playing.load(Relaxed));
                    note(
                        ui,
                        if !self.processing.echo_guard {
                            "Enable Echo Guard"
                        } else if !self.plan.active {
                            "Routing paused"
                        } else if self.relay_warning().is_some() {
                            "Paused"
                        } else if active {
                            "Video → Media"
                        } else if self.plan.video_pid != 0
                            && self.snapshot.routed_video_pid == self.plan.video_pid
                        {
                            "Ready"
                        } else if self.plan.video_pid != 0 {
                            "Checking app route"
                        } else {
                            "Waiting for Discord on Chat"
                        },
                    );
                }
            });
            if self.processing.discord_video {
                note(ui,"Set Discord to Auto or Chat in Apps. In Discord, select Clipify (Chat) explicitly for calls. Other Discord sounds also go to Media.");
            }
            ui.horizontal_wrapped(|ui|{
                note(ui,"Discord output");
                ui.colored_label(readable(ui,tint(1)),"Clipify (Chat)");
                ui.add_space(16.);
                note(ui,"Discord input");
                ui.colored_label(readable(ui,tint(3)),"Clipify (Microphone)");
            }).response.on_hover_text("Echo Guard mutes Discord’s direct headset session. Send games and music through Gaming or Media to include them in a stream.");
        });
    }
}

#[test]
fn mixer_layout_fits_minimum_width() {
    let ctx = Context::default();
    setup_fonts(&ctx);
    let mut app = Preview::new(false);
    app.plan.rules.overrides.clear();
    app.plan.rules.overrides.insert("discord.exe".into(), 1);
    app.output = "Headphones".into();
    app.processing.input = "Microphone".into();
    for theme in [themes::Theme::Slate, themes::Theme::Light] {
        app.appearance.value.theme = theme;
        app.appearance.value.apply(&ctx);
        for (page, driver) in [(1, false), (0, true), (1, true), (2, true)] {
            app.panel = page;
            app.snapshot.driver = driver;
            app.plan.active = driver;
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(980., 800.))),
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default()
                        .frame(Frame::new().inner_margin(22))
                        .show(ctx, |ui| {
                            let width = ui.available_width();
                            app.navigation(ui);
                            app.audio_reports(ui);
                            if page == 0 {
                                app.strips(ui)
                            } else {
                                app.page(ui)
                            }
                            assert!(
                                ui.min_rect().width() <= width + 1.,
                                "page {page} {driver} width {} > {width}",
                                ui.min_rect().width()
                            );
                        });
                },
            );
        }
    }
}
