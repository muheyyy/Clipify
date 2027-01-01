use super::*;
fn tone(ui: &Ui, d: u32, l: u32) -> Color32 {
    let theme = themes::current(ui);
    if !ui.visuals().dark_mode {
        return rgb(l);
    }
    if theme == themes::Theme::Oled || d >= 0x888888 {
        return rgb(d);
    }
    let (base, panel, _, _) = theme.palette();
    if d == 0x090909 {
        return panel;
    }
    if d == 0 {
        return base;
    }
    panel.lerp_to_gamma(Color32::WHITE, (d & 255) as f32 / 410.)
}
pub(super) fn muted(ui: &Ui) -> Color32 {
    if themes::current(ui)==themes::Theme::Slate {return rgb(0xa6b5d0);}
    tone(ui, 0xb6b6bc, 0x535f73)
}
pub(super) fn edge(ui: &Ui) -> Stroke {
    if themes::current(ui)==themes::Theme::Slate {return Stroke::new(1_f32,rgb(0x343b50));}
    Stroke::new(1.0_f32, tone(ui, 0x282828, 0xd7dce6))
}
pub(super) fn surface(ui: &Ui) -> Color32 {
    tone(ui, 0x090909, 0xffffff)
}
pub(super) fn symbol(ui: &Ui, i: usize, o: Pos2, c: Color32) {
    let p = ui.painter();
    let s = Stroke::new(1.45_f32, c);
    let xy = |x, y| o + vec2(x, y);
    let line = |pts: &[(f32, f32)]| {
        p.add(Shape::line(pts.iter().map(|&(x, y)| xy(x, y)).collect(), s));
    };
    let boxy = |x, y, w, h| {
        p.rect_stroke(
            Rect::from_center_size(xy(x, y), vec2(w, h)),
            2,
            s,
            StrokeKind::Inside,
        );
    };
    match i {
        0 => {
            p.circle_stroke(o, 7.5, s);
            line(&[(-7., 0.), (7., 0.)]);
            for k in [-1., 1.] {
                line(&[
                    (0., -7.),
                    (k * 2.7, -4.),
                    (k * 3., 0.),
                    (k * 2.7, 4.),
                    (0., 7.),
                ]);
            }
        }
        1 => {
            boxy(0., -1.5, 17., 12.);
            line(&[(0., 4.), (0., 7.)]);
            line(&[(-4., 7.), (4., 7.)]);
            p.circle_filled(xy(0., -1.5), 2.3, c);
        }
        2 => {
            for (x, h) in [(-6., -2.), (0., 3.), (6., -4.)] {
                line(&[(x, -7.), (x, h - 2.)]);
                line(&[(x, h + 2.), (x, 7.)]);
                p.circle_stroke(xy(x, h), 2., s);
            }
        }
        3 => {
            line(&[
                (-8., -2.),
                (-5., -2.),
                (-1., -6.),
                (-1., 6.),
                (-5., 2.),
                (-8., 2.),
                (-8., -2.),
            ]);
            line(&[(2., -3.), (3.5, 0.), (2., 3.)]);
            line(&[(5., -6.), (7., -3.), (7.5, 0.), (7., 3.), (5., 6.)]);
        }
        4 => {
            boxy(0., 0., 18., 13.);
            for x in [-5., -1.7, 1.7, 5.] {
                for y in [-3., 0.] {
                    p.circle_filled(xy(x, y), 0.85, c);
                }
            }
            line(&[(-4., 3.), (4., 3.)]);
        }
        5 => line(&[
            (-8., -5.),
            (-7., -6.),
            (-3., -6.),
            (-1., -4.),
            (7., -4.),
            (8., -3.),
            (8., 5.),
            (7., 6.),
            (-7., 6.),
            (-8., 5.),
            (-8., -5.),
        ]),
        6 => {
            for x in [-4., 4.] {
                for y in [-4., 4.] {
                    boxy(x, y, 6.6, 6.6);
                }
            }
        }
        7 => line(&[
            (0., -8.),
            (2.6, -2.8),
            (8., -2.),
            (4., 2.),
            (5., 7.),
            (0., 4.5),
            (-5., 7.),
            (-4., 2.),
            (-8., -2.),
            (-2.6, -2.8),
            (0., -8.),
        ]),
        8 => {
            p.circle_stroke(xy(-1.5, -1.5), 5., s);
            line(&[(2., 2.), (7., 7.)]);
        }
        9 => {
            boxy(0., -2., 7., 11.);
            line(&[
                (-6., 0.),
                (-5., 3.),
                (-3., 5.),
                (3., 5.),
                (5., 3.),
                (6., 0.),
            ]);
            line(&[(0., 5.), (0., 8.)]);
        }
        11 => {
            boxy(0., -1., 17., 12.);
            line(&[(-4., 5.), (-6., 8.), (0., 5.)]);
            for x in [-3.5, 3.5] {
                p.circle_filled(xy(x, -1.), 1.6, c);
            }
        }
        _ => {
            p.add(Shape::convex_polygon(
                vec![xy(-7., -10.), xy(10., 0.), xy(-7., 10.)],
                c,
                Stroke::NONE,
            ));
            p.add(Shape::convex_polygon(
                vec![xy(-7., -10.), xy(1., 0.), xy(-7., 10.)],
                Color32::from_white_alpha(150),
                Stroke::NONE,
            ));
        }
    }
}
pub fn tool(ui: &mut Ui, i: usize, active: bool, tip: &str) -> bool {
    let (r, b) = ui.allocate_exact_size(vec2(34., 32.), Sense::click());
    if b.hovered() || active {
        ui.painter().rect_filled(r, 6, tone(ui, 0x242424, 0xe1e5ef));
    }
    symbol(
        ui,
        i,
        r.center(),
        if active { rgb(0xee747c) } else { muted(ui) },
    );
    if active {
        ui.painter().line_segment(
            [r.center() - vec2(8., 8.), r.center() + vec2(8., 8.)],
            Stroke::new(2_f32, rgb(0xee747c)),
        );
    }
    b.on_hover_text(tip).clicked()
}
pub(super) fn switch(ui: &mut Ui, v: &mut bool) {
    let (r, b) = ui.allocate_exact_size(vec2(40., 22.), Sense::click());
    if b.clicked() {
        *v = !*v
    }
    ui.painter().rect_filled(
        r,
        11,
        if *v {
            ui.visuals().selection.bg_fill
        } else {
            tone(ui, 0x444444, 0x939cae)
        },
    );
    let t = ui.ctx().animate_bool(b.id,*v);
    ui.painter().rect_stroke(r,11,Stroke::new(1_f32,Color32::from_white_alpha(55)),StrokeKind::Inside);
    ui.painter().circle_filled(
        r.left_center() + vec2(11.+18.*t, 0.),
        8.,
        Color32::WHITE,
    );
}
pub(super) fn choices(ui: &mut Ui, labels: &[&str], selected: usize) -> usize {
    let mut result = selected;
    let cell = (ui.available_width() / labels.len() as f32).min(76.);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.;
        let (r, _) = ui.allocate_exact_size(vec2(cell * labels.len() as f32, 35.), Sense::hover());
        ui.painter().rect(
            r,
            8,
            tone(ui, 0x191919, 0xeef1f6),
            edge(ui),
            StrokeKind::Inside,
        );
        for (i, name) in labels.iter().enumerate() {
            let rect =
                Rect::from_min_size(r.min + vec2(i as f32 * cell, 0.), vec2(cell, 35.)).shrink(3.);
            let res = ui.interact(rect, ui.next_auto_id().with(i), Sense::click());
            if res.clicked() {
                result = i
            }
            if selected == i || res.hovered() {
                ui.painter().rect_filled(
                    rect,
                    6,
                    if selected == i {
                        tone(ui, 0x000000, 0xffffff)
                    } else {
                        tone(ui, 0x242424, 0xdfe4ef)
                    },
                );
            }
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                name,
                FontId::proportional(13.),
                if selected == i {
                    ui.visuals().strong_text_color()
                } else {
                    muted(ui)
                },
            );
        }
    });
    result
}
fn group(ui: &mut Ui, f: impl FnOnce(&mut Ui)) {
    Frame::new()
        .fill(surface(ui))
        .stroke(edge(ui))
        .corner_radius(ui.visuals().widgets.inactive.corner_radius.nw.saturating_add(5))
        .inner_margin(Margin::symmetric(17, 2))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.;
            f(ui);
        });
}
fn row(ui: &mut Ui, title: &str, hint: &str, width: f32, control: impl FnOnce(&mut Ui)) {
    hint_row(ui,title,hint,width,false,control);
}
fn hint_row(ui: &mut Ui,title:&str,hint:&str,width:f32,dot:bool,control:impl FnOnce(&mut Ui)){
    let total = ui.available_width();
    let w = width.min(total - 190.);
    let available = total - w - 22.;
    let p = ui.painter();
    let heading = p.layout(
        title.to_owned(),
        FontId::new(14.,medium_family()),
        ui.visuals().strong_text_color(),
        available,
    );
    let detail = p.layout(
        hint.to_owned(),
        FontId::new(12., detail_family()),
        muted(ui),
        available,
    );
    let block = heading.size().y + 4. + detail.size().y;
    let h = if ui.spacing().interact_size.y < 29. {
        60_f32
    } else {
        73_f32
    }
    .max(block + 16.);
    let (rect, _) = ui.allocate_exact_size(vec2(total, h), Sense::hover());
    let p = ui.painter();
    if rect.top() > ui.max_rect().top() + 1. {
        p.hline(rect.x_range(), rect.top(), edge(ui));
    }
    let pos = rect.left_center() - vec2(0., block * 0.5);
    let next = pos + vec2(0., heading.size().y + 4.);
    if dot{ui.painter().circle_filled(pos+vec2(heading.size().x+10.,heading.size().y/2.),4.,rgb(0xff485c));}
    p.galley(pos, heading, ui.visuals().strong_text_color());
    p.galley(next, detail, muted(ui));
    let bounds = Rect::from_min_max(rect.right_top() - vec2(w, 0.), rect.max);
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt(title)
            .max_rect(bounds)
            .layout(Layout::left_to_right(Align::Center)),
    );
    child.spacing_mut().item_spacing = vec2(6., 5.);
    child.spacing_mut().slider_width = (w - 85.).max(60.);
    control(&mut child);
}
fn caption(ui: &mut Ui, s: &str) {
    ui.add_space(12.);
    ui.label(
        RichText::new(s.to_uppercase())
            .strong()
            .size(11.)
            .extra_letter_spacing(1.)
            .color(muted(ui)),
    );
}
fn field<'a>(ui: &Ui, text: &'a mut String, hint: &str) -> TextEdit<'a> {
    TextEdit::singleline(text)
        .margin(Margin::symmetric(8, 6))
        .hint_text(RichText::new(hint).color(muted(ui).gamma_multiply(0.6)))
}
/// Games the user added to the Discord presence, and the form to add one.
fn custom_games(ui: &mut Ui, d: &mut discord::Settings, de: bool) {
    let t = |a, b| if de { b } else { a };
    let form = Id::new("discord_add_game");
    let mut draft: discord::CustomGame = ui.data(|m| m.get_temp(form)).unwrap_or_default();
    group(ui, |ui| {
        let mut remove = None;
        for (i, game) in d.custom.iter().enumerate() {
            ui.push_id(&game.exe, |ui| {
                row(ui, &game.name, &game.exe, 150., |ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if art::text_button(ui, t("Remove", "Entfernen"), false).clicked() {
                            remove = Some(i);
                        }
                        let mut on = !d.hidden.contains(&game.name);
                        switch(ui, &mut on);
                        if on {
                            d.hidden.remove(&game.name);
                        } else {
                            d.hidden.insert(game.name.clone());
                        }
                    });
                });
            });
        }
        if let Some(i) = remove {
            d.remove(i);
        }
        row(ui, t("Program", "Programm"), t("Pick a running game or enter its .exe.", "Laufendes Spiel wählen oder .exe eintragen."), 330., |ui| {
            let edit = field(ui, &mut draft.exe, "game.exe").desired_width(ui.available_width() - 158.);
            ui.add(edit);
            ComboBox::from_id_salt("discord_running").width(130.).selected_text(t("Running…", "Laufende…")).show_ui(ui, |ui| {
                // Listing processes every frame would be wasteful.
                let cache = Id::new("discord_running_list");
                let now = ui.input(|i| i.time);
                let list = match ui.data(|m| m.get_temp::<(f64, Vec<String>)>(cache)) {
                    Some((at, list)) if now - at < 3. => list,
                    _ => {
                        let list = foreground::windowed_programs();
                        ui.data_mut(|m| m.insert_temp(cache, (now, list.clone())));
                        list
                    }
                };
                for exe in list {
                    if ui.selectable_label(draft.exe == exe, &exe).clicked() {
                        draft.exe = exe;
                    }
                }
            });
        });
        row(ui, t("Name in Discord", "Name in Discord"), t("Leave empty to use the file name.", "Leer lassen, um den Dateinamen zu verwenden."), 330., |ui| {
            let edit = field(ui, &mut draft.name, "").desired_width(ui.available_width() - 20.).char_limit(80);
            ui.add(edit);
        });
        row(ui, t("Picture link (optional)", "Bild-Link (optional)"), t("Starts with https://. Without one the Clipify logo is shown.", "Beginnt mit https://. Ohne Link erscheint das Clipify-Logo."), 330., |ui| {
            let edit = field(ui, &mut draft.image, "https://").desired_width(ui.available_width() - 20.).char_limit(256);
            ui.add(edit);
        });
        let parsed = discord::CustomGame::parse(&draft.name, &draft.exe, &draft.image);
        let duplicate = parsed.as_ref().is_some_and(|g| d.custom.iter().any(|c| c.exe == g.exe));
        let hint = if duplicate {
            t("This program is already in your list.", "Dieses Programm steht schon in deiner Liste.")
        } else {
            t("Shown as long as the game is running.", "Wird angezeigt, solange das Spiel läuft.")
        };
        row(ui, t("Add game", "Spiel hinzufügen"), hint, 150., |ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_enabled_ui(parsed.is_some() && !duplicate, |ui| {
                    if art::text_button(ui, t("Add", "Hinzufügen"), false).clicked() {
                        d.custom.extend(parsed);
                        draft = Default::default();
                    }
                });
            });
        });
    });
    ui.data_mut(|m| m.insert_temp(form, draft));
}
impl App {
    pub(super) fn options(&mut self, ctx: &Context) {
        let de = self.p.de;
        let t = |a, b| if de { b } else { a };
        let names = if de {
            [
                "Sprache",
                "Aufnahme",
                "Qualität",
                "Audiospuren",
                "Tastenkürzel",
                "Speicher",
                "System",
                "Aussehen",
                "Discord",
            ]
        } else {
            [
                "Language",
                "Capture",
                "Quality",
                "Audio tracks",
                "Hotkeys",
                "Storage",
                "System",
                "Appearance",
                "Discord",
            ]
        };
        let small = ctx.screen_rect().width() < 1040.;
        let side = if small { 190. } else { 222. };
        let nav_height=((ctx.available_rect().height()-184.)/9.).clamp(25.,36.);
        SidePanel::left("nav")
            .exact_width(side)
            .resizable(false)
            .show_separator_line(false)
            .frame(chrome::panel(ctx,self.p.theme,10,12))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 3.;
                let w = ui.available_width();
                ui.horizontal(|ui|{
                    ui.add_space(6.);
                    ui.strong(t("Settings","Einstellungen"));
                });
                ui.add_space(5.);
                ui.separator();
                ui.add_space(6.);
                Frame::new()
                    .inner_margin(Margin::symmetric(9, 4))
                    .fill(ui.visuals().panel_fill)
                    .stroke(edge(ui))
                    .corner_radius(8)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(vec2(16., 26.), Sense::hover());
                            symbol(ui, 8, r.center(), muted(ui));
                            ui.add(
                                TextEdit::singleline(&mut self.filter)
                                    .frame(false)
                                    .desired_width(w - 48.)
                                    .hint_text(t("Search settings", "Einstellungen suchen")),
                            );
                        });
                    });
                ui.add_space(7.);
                ui.separator();
                ui.add_space(7.);
                let mut count = 0;
                for (i, n) in names.iter().enumerate() {
                    if !format!(
                        "{} {}",
                        n,
                        [
                            "English Deutsch",
                            "monitor buffer replay start duration länge sound preview notification volume ton lautstärke vorschau",
                            "resolution bitrate codec fps bildrate auflösung voreinstellung stretch to screen valorant strecken bildschirm",
                            "mic sonar mix mikrofon audio mixer install installieren",
                            "shortcut keys speichern",
                            "folder path ordner spiel",
                            "logs tray version diagnose updates github aktualisierung autostart start windows sign in minimized minimiert smart idle pause inaktivität ruhemodus",
                            "color theme design farbe vorschau",
                            "discord rich presence status game games spiele activity aktivität button"
                        ][i]
                    )
                    .to_lowercase()
                    .contains(&self.filter.trim().to_lowercase())
                    {
                        continue;
                    }
                    count += 1;
                    let (r, b) = ui.allocate_exact_size(vec2(w,nav_height), Sense::click());
                    let b=b.on_hover_cursor(CursorIcon::PointingHand);
                    if b.clicked() {
                        self.section = i;
                    }
                    if self.section==i {self.p.visit(i);}
                    let active = self.section == i;
                    if active || b.hovered() {
                        ui.painter().rect_filled(
                            r,
                            7,
                            if active {
                                ui.visuals().selection.bg_fill.gamma_multiply(0.13)
                            } else {
                                tone(ui, 0x111111, 0xdfe4ed)
                            },
                        );
                    }
                    if i<8 && self.p.setup_pending & (1u8 << i) != 0{
                        ui.painter().circle_filled(r.right_center()-vec2(14.,0.),4.,rgb(0xff485c));
                    }
                    let c = if active {
                        let accent=ui.visuals().selection.bg_fill;
                        ui.painter().rect_filled(Rect::from_center_size(r.left_center()+vec2(2.,0.),vec2(3.,16.)),2,accent);
                        accent.lerp_to_gamma(ui.visuals().strong_text_color(),0.24)
                    } else {
                        muted(ui)
                    };
                    symbol(
                        ui,
                        if i==8{11}else{i},
                        r.left_center() + vec2(19., 0.),
                        if active {
                            ui.visuals().selection.bg_fill
                        } else {
                            c
                        },
                    );
                    ui.painter().text(
                        r.left_center() + vec2(40., 0.),
                        Align2::LEFT_CENTER,
                        n,
                        FontId::proportional(14.),
                        c,
                    );
                }
                if count == 0 {
                    ui.weak(t("No matches", "Keine Treffer"));
                }
                ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                    ui.add_space(3.);
                    ui.horizontal(|ui| {
                        ui.add_space(6.);
                        ui.label(RichText::new(concat!("v", env!("CARGO_PKG_VERSION")))
                            .font(FontId::new(12., detail_family())).color(muted(ui)));
                    });
                    ui.separator();
                });
            });
        CentralPanel::default().frame(chrome::panel(ctx,self.p.theme,if small{12}else{24},15)).show(ctx,|ui|{
ui.spacing_mut().interact_size.y=if self.p.compact{26.}else{30.};
ui.spacing_mut().button_padding=vec2(10.,6.);
ui.visuals_mut().slider_trailing_fill=true;

ui.visuals_mut().handle_shape=style::HandleShape::Circle;
ui.visuals_mut().widgets.inactive.bg_fill=tone(ui,0x292929,0xdde1eb);
ui.visuals_mut().widgets.inactive.weak_bg_fill=tone(ui,0x191919,0xeff1f6);
ui.visuals_mut().widgets.inactive.fg_stroke.color=tone(ui,0xf3f4fa,0x343849);
ui.horizontal(|ui|{
    let (r,_)=ui.allocate_exact_size(vec2(32.,32.),Sense::hover());
    let accent=ui.visuals().selection.bg_fill;
    ui.painter().rect_filled(r,10,accent.gamma_multiply(0.13));
    symbol(ui,if self.section==8{11}else{self.section},r.center(),accent);
    ui.heading(RichText::new(names[self.section]).font(FontId::new(21.,heading_family())).strong());
});
ui.add_space(5.);
ui.separator();
ui.add_space(6.);
ScrollArea::vertical().id_salt(self.section).auto_shrink([false,false]).show(ui,|ui|{
let margin=((ui.available_width()-882.)*0.5).max(0.);
ui.horizontal_top(|ui|{ui.spacing_mut().item_spacing.x=0.;ui.add_space(margin);ui.vertical(|ui|{ui.spacing_mut().item_spacing.x=9.;
ui.set_width((ui.available_width()-8.).min(880.));
let c=&mut self.p.cfg;

match self.section{
0=>{caption(ui,t("Interface","Oberfläche"));group(ui,|ui|row(ui,t("App language","App-Sprache"),t("Choose the language used in Clipify.","Sprache der Benutzeroberfläche."),152.,|ui|self.p.de=choices(ui,&["English","Deutsch"],de as usize)==1));},
1=>{caption(ui,t("Instant replay","Replay-Puffer"));group(ui,|ui|{
row(ui,t("Replay length","Cliplänge"),t("Keep the last 5 seconds to 10 minutes.","Letzte 5 Sekunden bis 10 Minuten speichern."),232.,|ui|{ui.add(Slider::new(&mut c.buffer_seconds,5..=600).suffix(" s"));});
row(ui,"Monitor",t("Choose the display to record.","Bildschirm für die Aufnahme auswählen."),242.,|ui|{
let label=|m:&MonitorInfo|format!("Monitor {}   ·   {} × {}",m.index+1,m.width,m.height);
let selected=self.monitors.iter().find(|m|c.selected_monitor(m)).map(label)
    .unwrap_or_else(||t("Monitor unavailable","Monitor nicht verfügbar").to_owned());
ComboBox::from_id_salt("monitor").width(ui.available_width()).selected_text(selected).show_ui(ui,|ui|{
    for m in &self.monitors {
        if ui.selectable_label(c.selected_monitor(m),label(m)).on_hover_text(&m.name).clicked(){
            c.select_monitor(m);
        }
    }
});});
row(ui,t("Start recording on launch","Beim Start aufnehmen"),t("Start the replay buffer when Clipify opens.","Puffer beim Öffnen von Clipify starten."),40.,|ui|switch(ui,&mut self.p.auto));
row(ui,t("Desktop Duplication","Desktopduplizierung"),t("Use the alternate capture method for this session. Takes effect on the next recording start.","Alternative Aufnahme für diese Sitzung. Gilt ab dem nächsten Aufnahmestart."),40.,|ui|switch(ui,&mut self.prefer_duplication));
});
caption(ui,t("Clip confirmation","Clip-Bestätigung"));
group(ui,|ui|{
row(ui,t("Save sound","Speicherton"),t("Set to 0% for a visual notification only.","Bei 0 % erscheint nur die Einblendung."),264.,|ui|{
ui.spacing_mut().slider_width=96.;
themes::volume_slider(ui,Slider::new(&mut self.p.save_volume,0..=100).suffix(" %"));
if art::text_button(ui,t("Preview","Vorschau"),false).clicked(){feedback::show(self.p.save_volume,de,true,self.p.save_sound);}
});
row(ui,t("Sound effect","Toneffekt"),t("Plays when a clip is saved.","Wird beim Speichern eines Clips abgespielt."),264.,|ui|{
    ComboBox::from_id_salt("save_sound").width(ui.available_width()).selected_text(self.p.save_sound.label()).show_ui(ui,|ui|{
        for sound in feedback::Sound::ALL {
            ui.selectable_value(&mut self.p.save_sound,sound,sound.label());
        }
    });
});
});},
2=>{caption(ui,t("Recording profile","Aufnahmeprofil"));group(ui,|ui|{
row(ui,if preset(c)==4{t("Quality preset · Custom","Voreinstellung · Eigene")}else{t("Quality preset","Voreinstellung")},t("Changing quality restarts capture after 3 seconds.","Aufnahme startet nach 3 Sekunden neu."),288.,|ui|{
let names=if de{["Niedrig","Mittel","Hoch","Ultra"]}else{["Low","Medium","High","Ultra"]};
let old=preset(c);let new=choices(ui,&names,old);if new!=old{apply(c,new)}});});
caption(ui,"Video");group(ui,|ui|{
row(ui,t("Resolution","Auflösung"),t("Maximum height except when stretching VALORANT.","Maximale Höhe, außer bei gestrecktem VALORANT."),210.,|ui|{let v=[0,720,1080];let i=choices(ui,&["Native","720p","1080p"],v.iter().position(|&n|n==c.height).unwrap_or(3));if i<3{c.height=v[i]};});
row(ui,t("Stretch to screen","Auf Bildschirm strecken"),t("VALORANT only. Fill 16:9 when playing fullscreen at a narrower resolution.","Nur VALORANT. Schmalere Vollbildauflösungen auf 16:9 strecken."),44.,|ui|switch(ui,&mut c.valorant_stretch));
row(ui,t("Frame rate","Bildrate"),t("Frames recorded per second.","Aufgenommene Bilder pro Sekunde."),216.,|ui|{let v=[30,60,120];let i=choices(ui,&["30 fps","60 fps","120 fps"],v.iter().position(|&n|n==c.target_fps).unwrap_or(4));if i<3{c.target_fps=v[i]};});
row(ui,"Bitrate",t("Higher quality uses more storage.","Mehr Qualität benötigt mehr Speicher."),264.,|ui|{
let mut rate=c.bitrate_kbps/1000;if ui.add(Slider::new(&mut rate,2..=80).show_value(false)).changed(){c.bitrate_kbps=rate*1000;}ui.label(format!("{rate} Mbit/s"));});
row(ui,"Codec",t("H.264 works on more devices. HEVC saves space.","H.264 ist kompatibler. HEVC spart Platz."),150.,|ui|c.codec=if choices(ui,&["H.264","HEVC"],(c.codec==Codec::Hevc)as usize)==1{Codec::Hevc}else{Codec::H264});
row(ui,"Encoder",t("Selected automatically during capture.","Automatische Auswahl bei Aufnahme."),230.,|ui|{ui.with_layout(Layout::right_to_left(Align::Center),|ui|{ui.add(Label::new(RichText::new(if self.running{&self.stats.encoder.friendly_name}else{t("Automatic","Automatisch")}).color(muted(ui))).truncate());});});});},
3=>{
caption(ui,"Clipify Mixer");
gallery::channel_card(ui,ui.visuals().selection.bg_fill,false,false,|ui|{
    if !self.p.streammix.assigned {
        ui.label(t("Record games, chat, media and your mic separately.","Spiel, Chat, Medien und Mikrofon getrennt aufnehmen."));
        ui.small(t("The SAR driver needs admin approval. Setup restarts capture and clears your unsaved replay.","Der SAR-Treiber benötigt Administratorrechte. Die Einrichtung startet die Aufnahme neu und leert den Replay-Puffer."));
    }
    self.mixer_setup.settings(ui,&mut self.p.streammix,de);
});
caption(ui,t("Microphone","Mikrofon"));
audio_ui::switch_row(ui,&mut self.p.mute,t("Mute microphone","Mikrofon stumm"),t("Silence all microphone inputs.","Alle Mikrofoneingänge stummschalten."),true,de);
caption(ui,&format!("{}    {}/6",names[3],c.audio_tracks.len()));
let mut remove=None;
for (i,a) in c.audio_tracks.iter_mut().enumerate(){
    ui.push_id(i,|ui|{
        if audio_ui::recording_track(ui,a,&mut self.p.icons,&self.devices,&self.stats,i,self.running,self.p.mute,de) {
            remove=Some(i);
        }
    });
    ui.add_space(4.);
}
if let Some(i)=remove{c.audio_tracks.remove(i);}
ui.horizontal(|ui|{
if c.audio_tracks.len()<6{audio_ui::selector(ui,"add",208.,ui.visuals().selection.bg_fill,t("+  Add audio track","+  Audiospur hinzufügen"),|ui|{
ui.set_max_width(470.);
for (name,src) in [("System".to_owned(),TrackSource::System),("Mic".to_owned(),TrackSource::Mic)].into_iter().chain(self.devices.iter().map(|d|(d.name.clone(),if d.kind=="render"{TrackSource::Device{device_id:d.id.clone()}}else{TrackSource::Input{device_id:d.id.clone()}}))){if !c.audio_tracks.iter().any(|a|a.source==src)&&ui.selectable_label(false,&name).clicked(){c.audio_tracks.push(track(name,src));}}});}
if art::text_button(ui,t("Refresh devices","Geräte aktualisieren"),false).clicked(){self.devices=mixer::ui_devices();}});
ui.label(RichText::new(t("Using separate Sonar channels? Remove System to avoid recording audio twice.","Bei einzelnen Sonar-Kanälen System entfernen, um doppelten Ton zu vermeiden.")).color(muted(ui)).size(12.));},
4=>{caption(ui,t("Global shortcuts","Globale Tastenkürzel"));group(ui,|ui|row(ui,t("Save clip","Clip speichern"),t("Click the shortcut, then press a key or combination. Esc cancels.","Klicken und Tastenkombination drücken. Esc bricht ab."),275.,|ui|{
let picking=shell::picking();
if ui.add_sized([220.,34.],Button::new(if picking{t("Press keys…","Tasten drücken…").into()}else{shell::shortcut(self.p.key)}).selected(picking)).clicked(){shell::listen(!picking);}
if crate::art::button(ui,crate::art::Icon::Reset,"",t("Restore Ctrl + Shift + F8","Strg + Shift + F8 wiederherstellen"),false).clicked(){shell::listen(false);self.p.key=0x677;}
}));},
5=>{caption(ui,t("Clip library","Bibliothek"));group(ui,|ui|{
row(ui,t("Clip folder","Speicherort"),t("Choose where new clips are saved.","Speicherort für neue Clips."),360.,|ui|{ui.add(TextEdit::singleline(&mut self.path).desired_width(ui.available_width()-106.));if art::text_button(ui,t("Apply","Übernehmen"),false).clicked(){let p=PathBuf::from(self.path.trim());if p.is_absolute()&&fs::create_dir_all(&p).is_ok(){c.output_dir=p;}else{self.notice=t("Invalid folder","Ungültiger Ordner").into()}}});
row(ui,t("Group by active app","Nach App sortieren"),t("Save clips in a subfolder for each app.","Für jede App einen Unterordner anlegen."),40.,|ui|switch(ui,&mut self.p.group));});},
6=>{
caption(ui,t("Startup","Autostart"));
group(ui,|ui|{
hint_row(ui,t("Start with Windows","Mit Windows starten"),t("Launch Clipify when you sign in.","Clipify bei der Anmeldung starten."),40.,self.p.streammix.startup_dots,|ui|{
    let mut enabled=self.login_start;
    switch(ui,&mut enabled);
    if enabled!=self.login_start{
        match startup::set(enabled){
            Ok(())=>self.login_start=enabled,
            Err(e)=>self.notice=e.to_string(),
        }
    }
});
hint_row(ui,t("Start minimized to tray","Im Infobereich starten"),t("Hide the window at sign-in. Manual launches still open normally.","Nur bei der Windows-Anmeldung minimiert starten."),40.,self.p.streammix.startup_dots,|ui|{
    ui.add_enabled_ui(self.login_start,|ui|switch(ui,&mut self.p.start_minimized));
});
});
caption(ui,"Smart Idle");
group(ui,|ui|{
row(ui,t("Pause replay when idle","Replay bei Inaktivität pausieren"),t("Clears the replay on lock or inactivity. Full recordings continue.","Leert den Puffer bei Sperre oder Inaktivität. Manuelle Aufnahmen laufen weiter."),40.,|ui|switch(ui,&mut self.p.smart_idle));
row(ui,t("Idle timeout","Wartezeit"),t("Media playback, fullscreen apps and controller input keep capture active.","Medien, Vollbild und Controller halten die Aufnahme aktiv."),120.,|ui|{
    ui.add_enabled_ui(self.p.smart_idle,|ui|{
        ComboBox::from_id_salt("smart_idle_time").width(110.).selected_text(format!("{} min",self.p.idle_minutes)).show_ui(ui,|ui|{
            for n in [5,10,15,30,60] {ui.selectable_value(&mut self.p.idle_minutes,n,format!("{n} min"));}
        });
    });
});
});
caption(ui,"Updates");
group(ui,|ui|{
row(ui,t("Automatic update checks","Automatische Update-Suche"),t("Check GitHub at startup and every six hours.","Beim Start und alle sechs Stunden auf GitHub prüfen."),40.,|ui|switch(ui,&mut self.p.auto_updates));
self.updates.session(self.running,self.recording || self.editor.is_some() || self.mixer_setup.installing());
if self.updates.ui(ui,de){self.quit=true;ctx.send_viewport_cmd(ViewportCommand::Close);}
});
caption(ui,"Clipify");group(ui,|ui|{
row(ui,t("Diagnostics","Diagnose"),&format!("{:.1} fps   ·   {} {}",self.stats.capture_fps,self.stats.dropped_frames,t("frames dropped","verworfene Bilder")),146.,|ui|{if art::text_button(ui,t("Open logs","Protokolle öffnen"),false).clicked(){open(home())}});
row(ui,t("Memory usage","Arbeitsspeicher"),t("Total RAM includes the replay buffer.","Der Replay-Puffer ist im Gesamtwert enthalten."),230.,|ui|{ui.label(format!("{} MiB  ·  {} MiB {}",self.stats.process_rss_bytes>>20,self.stats.ring_bytes>>20,t("replay","Puffer")));});
row(ui,t("Close to system tray","Im Infobereich behalten"),t("Keep recording when you close the window.","Beim Schließen weiter aufnehmen."),40.,|ui|switch(ui,&mut self.p.tray));});
ui.add_space(10.);if ui.button(RichText::new(t("Quit Clipify","Clipify beenden")).color(tone(ui,0xff8585,0xb82b33))).clicked(){self.quit=true;ctx.send_viewport_cmd(ViewportCommand::Close);}},
8=>{
let d=&mut self.p.discord;
caption(ui,"Rich Presence");
group(ui,|ui|{
row(ui,t("Show in Discord","In Discord anzeigen"),t("Show that you are clipping. Changes apply within 5 seconds.","Zeigt, dass du Clips aufnimmst. Änderungen gelten nach bis zu 5 Sekunden."),40.,|ui|switch(ui,&mut d.enabled));
row(ui,t("Get Clipify button","Button „Get Clipify“"),t("Link to Clipify on GitHub.","Link zu Clipify auf GitHub."),40.,|ui|switch(ui,&mut d.button));
row(ui,t("Show above games","Vor Spielen anzeigen"),t("Puts Clipify first while you play. Discord then says “Competing in” instead of “Playing”.","Zeigt Clipify beim Spielen zuerst. In Discord steht dann „Competing in“ statt „Playing“."),40.,|ui|switch(ui,&mut d.on_top));
});
caption(ui,t("Detected games","Erkannte Spiele"));
ui.add_enabled_ui(d.enabled,|ui|group(ui,|ui|{
for (name,..) in discord::GAMES{
    row(ui,name,t("Show this game by name.","Dieses Spiel mit Namen anzeigen."),40.,|ui|{
        let mut on=!d.hidden.contains(*name);
        switch(ui,&mut on);
        if on{d.hidden.remove(*name);}else{d.hidden.insert((*name).to_owned());}
    });
}
}));
caption(ui,t("Your games","Eigene Spiele"));
ui.add_enabled_ui(d.enabled,|ui|custom_games(ui,d,de));},
_=>{caption(ui,t("Theme","Design"));themes::picker(ui,&mut self.p);group(ui,|ui|{

row(ui,t("Accent color","Akzentfarbe"),t("Buttons, switches and trim markers.","Schaltflächen, Schalter und Schnittmarken."),206.,|ui|{for col in [[141,123,255],[66,154,255],[36,182,144],[246,135,72],[236,99,137]]{let (r,b)=ui.allocate_exact_size(vec2(25.,26.),Sense::click());ui.painter().circle_filled(r.center(),9.,Color32::from_rgb(col[0],col[1],col[2]));if col==self.p.accent{ui.painter().circle_stroke(r.center(),11.5,Stroke::new(1.5_f32,muted(ui)));}if b.clicked(){self.p.accent=col;}}ui.color_edit_button_srgb(&mut self.p.accent);});
row(ui,t("Compact spacing","Kompakte Ansicht"),t("Reduce space between controls.","Weniger Abstand zwischen Elementen."),40.,|ui|switch(ui,&mut self.p.compact));
row(ui,t("Corners","Ecken"),t("Round the edges of cards and buttons.","Rundung von Karten und Schaltflächen."),220.,|ui|{ui.add(Slider::new(&mut self.p.round,0..=16).suffix(" px"));});});
caption(ui,t("Clip library","Bibliothek"));group(ui,|ui|{
row(ui,t("Thumbnail size","Vorschaugröße"),t("Set the width of clip previews.","Breite der Vorschaukarten."),220.,|ui|{ui.add(Slider::new(&mut self.p.size,190.0..=450.).integer().suffix(" px"));});
row(ui,t("Show clip details","Clip-Details anzeigen"),t("Show title, file size and video quality.","Titel, Dateigröße und Qualität anzeigen."),40.,|ui|switch(ui,&mut self.p.details));});}
}
ui.add_space(32.);});});});});
    }
}
