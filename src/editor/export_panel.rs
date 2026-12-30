use super::*;

pub(super) type Scene = (ColorImage, image::RgbaImage);

// Decode the finished MP4 on the export worker. Original mode can include
// keyframe preroll, so skip that when choosing the scene.
pub(super) fn scene(path: &Path, preroll: f32, duration: f32) -> Option<Scene> {
    let at = preroll.max(0.) + (duration * 0.35).clamp(0., 4.);
    let png = library::extract_frame_png(path, at, 800).ok()?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(png.rsplit(',').next()?)
        .ok()?;
    let img = image::load_from_memory(&bytes).ok()?;
    let thumb = img.thumbnail(160, 100).to_rgba8();
    let preview = ColorImage::from_rgba_unmultiplied(
        [img.width() as usize, img.height() as usize],
        img.to_rgba8().as_raw(),
    );
    Some((preview, thumb))
}

impl Editor {
    fn create_mp4(&mut self) {
        let date = chrono::DateTime::from_timestamp_millis(self.clip.created_unix_ms)
            .unwrap_or_default()
            .with_timezone(&chrono::Local);
        let name = format!(
            "{} {}",
            self.clip
                .game
                .as_deref()
                .unwrap_or("Desktop")
                .trim_end_matches(".exe")
                .replace(['_', '-'], " "),
            date.format("%d-%m")
        );
        let (tx, edit, path, gains, size) = (
            self.tx.clone(),
            self.edit.clone(),
            PathBuf::from(&self.clip.path),
            self.gains(),
            self.size,
        );
        self.progress = Some(0.);
        self.error.clear();
        thread::spawn(move || {
            let _ = tx.send(match export(&path, &name, &edit, &gains, size, &tx) {
                Ok((p, s)) => {
                    let preview = scene(&p, edit.start - s, edit.end - edit.start);
                    Msg::Ready(p, s, preview)
                }
                Err(e) => Msg::Error(e),
            });
        });
    }
    pub(super) fn export_panel(&mut self, ctx: &Context, de: bool) {
        let t = |a, b| if de { b } else { a };
        Modal::new(Id::new("share"))
            .frame(Frame::NONE)
            .show(ctx, |ui| {
                ui.set_width((ctx.screen_rect().width() - 28.).clamp(300., 474.));
                let accent = ui.visuals().selection.bg_fill;
                gallery::channel_card(ui, accent, false, false, |ui| {
                    let ready = self.result.is_some();
                    let muted = settings::muted(ui);
                    ui.spacing_mut().item_spacing.y = 10.;
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(32., 32.), Sense::hover());
                        gallery::glass(ui, r, 10, false, Some(accent.gamma_multiply(0.18)));
                        art::draw(ui, Icon::Export, r.center(), accent);
                        ui.heading(if ready {
                            t("Ready to share", "Bereit zum Teilen")
                        } else {
                            t("Export clip", "Clip exportieren")
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if self.progress.is_none()
                                && art::button(ui, Icon::Close, "", t("Close", "Schließen"), false)
                                    .clicked()
                            {
                                self.share = false;
                                self.result = None;
                            }
                        });
                    });
                    if !self.share {
                        return;
                    }
                    let texture = match &self.result {
                        Some((_, _, scene)) => scene.as_ref().map(|(tex, _)| tex),
                        None => self.frame.as_ref(),
                    };
                    let width = ui.available_width();
                    let height =
                        (width * 9. / 16.).min((ctx.screen_rect().height() - 305.).max(96.));
                    let (r, response) = ui.allocate_exact_size(
                        vec2(width, height),
                        if ready { Sense::drag() } else { Sense::hover() },
                    );
                    let painter = ui.painter();
                    painter.rect_filled(r, 12, Color32::BLACK);
                    if let Some(texture) = texture {
                        let sz = texture.size_vec2();
                        let fit = sz * (width / sz.x).min(height / sz.y);
                        Image::new(texture)
                            .corner_radius(10)
                            .paint_at(ui, Rect::from_center_size(r.center(), fit));
                    }
                    let badge = Rect::from_min_size(r.left_top() + vec2(10., 10.), vec2(159., 24.));
                    painter.rect_filled(badge, 7, Color32::from_black_alpha(192));
                    painter.text(
                        badge.center(),
                        Align2::CENTER_CENTER,
                        format!("{} – {}", time(self.edit.start), time(self.edit.end)),
                        FontId::monospace(11.),
                        Color32::WHITE,
                    );
                    if ready {
                        let hover = response.hovered() || response.dragged();
                        let pill = Rect::from_center_size(
                            r.center_bottom() - vec2(0., 29.),
                            vec2(206., 34.),
                        );
                        painter.rect_filled(pill, 17, Color32::from_black_alpha(214));
                        painter.rect_stroke(
                            pill,
                            17,
                            Stroke::new(
                                1_f32,
                                if hover {
                                    accent
                                } else {
                                    Color32::from_white_alpha(92)
                                },
                            ),
                            StrokeKind::Inside,
                        );
                        art::draw(
                            ui,
                            Icon::Grip,
                            pill.left_center() + vec2(18., 0.),
                            Color32::WHITE,
                        );
                        painter.text(
                            pill.center() + vec2(9., 0.),
                            Align2::CENTER_CENTER,
                            t("Drag MP4 to Discord", "MP4 zu Discord ziehen"),
                            FontId::proportional(13.),
                            Color32::WHITE,
                        );
                        if hover {
                            painter.rect_stroke(
                                r,
                                12,
                                Stroke::new(2_f32, accent),
                                StrokeKind::Inside,
                            );
                        }
                    }
                    if let Some(v) = self.progress {
                        ui.label(t("Creating MP4…", "MP4 wird erstellt…"));
                        ui.add(ProgressBar::new(v).show_percentage());
                    } else if let Some((path, snap, scene)) = &self.result {
                        if response.on_hover_cursor(CursorIcon::Grab).drag_started() {
                            unsafe {
                                let h =
                                    windows::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow();
                                if let Err(e) = crate::drag::drag_preview(
                                    h.0 as _,
                                    std::slice::from_ref(path),
                                    scene.as_ref().map(|(_, thumb)| thumb),
                                ) {
                                    self.error = e.to_string();
                                }
                            }
                        }
                        let size = fs::metadata(path).map_or(0, |m| m.len());
                        ui.add(
                            Label::new(
                                RichText::new(
                                    path.file_name().unwrap_or_default().to_string_lossy(),
                                )
                                .strong(),
                            )
                            .truncate(),
                        );
                        ui.colored_label(
                            muted,
                            format!(
                                "{:.2} MB   ·   {} {}",
                                size as f32 / 1048576.,
                                t("Starts at", "Beginn"),
                                time(*snap)
                            ),
                        );
                        if self.size > 0 && size > self.size * 1048576 {
                            ui.colored_label(
                                rgb(0xff9955),
                                t("Above target size", "Größer als Zielgröße"),
                            );
                        }
                        let directory = path.parent().unwrap().to_owned();
                        ui.horizontal_wrapped(|ui| {
                            let folder = t("Show in Explorer", "Im Explorer anzeigen");
                            if art::button(ui, Icon::Folder, folder, folder, false).clicked() {
                                open(&directory)
                            }
                            let again = t("Another size", "Andere Größe");
                            if art::button(ui, Icon::Reset, again, again, false).clicked() {
                                self.result = None;
                                self.size = 0;
                                self.error.clear();
                            }
                        });
                    } else {
                        ui.horizontal(|ui| {
                            let w = (ui.available_width() - 3. * ui.spacing().item_spacing.x) / 4.;
                            for n in [0, 10, 50, 100] {
                                let label = if n == 0 {
                                    "Original".into()
                                } else {
                                    format!("{n} MB")
                                };
                                let selected = self.size == n;
                                let (rect, res) =
                                    ui.allocate_exact_size(vec2(w, 34.), Sense::click());
                                let res = res.on_hover_cursor(CursorIcon::PointingHand);
                                res.widget_info(|| WidgetInfo::selected(WidgetType::RadioButton,ui.is_enabled(),selected,&label));
                                let ink = art::surface(ui, rect, &res, selected);
                                ui.painter().text(
                                    rect.center(),
                                    Align2::CENTER_CENTER,
                                    label,
                                    FontId::proportional(13.),
                                    ink,
                                );
                                if res.clicked() {
                                    self.size = n;
                                }
                            }
                        });
                        ui.colored_label(
                            muted,
                            if self.size == 0 {
                                t(
                                    "Temporary MP4 · May start at an earlier keyframe.",
                                    "Temporäre MP4 · Kann am vorherigen Schlüsselbild beginnen.",
                                )
                            } else {
                                t(
                                    "Temporary MP4 · Final size may vary.",
                                    "Temporäre MP4 · Die Dateigröße kann abweichen.",
                                )
                            },
                        );
                        ui.horizontal(|ui| {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let create = t("Create MP4", "MP4 erstellen");
                                if art::button(ui, Icon::Export, create, create, true).clicked() {
                                    self.create_mp4();
                                }
                            })
                        });
                    }
                    if !self.error.is_empty() {
                        ui.colored_label(rgb(0xff8177), &self.error);
                    }
                });
            });
    }
}
