use super::*;
mod meter;
pub(crate) use meter::Meter;
// The whole row is one checkbox target, including the label and thumb.
fn paint_switch(ui: &Ui, rect: Rect, on: bool, hover: bool, de: bool) {
    let accent = ui.visuals().selection.bg_fill;
    let off = if ui.visuals().dark_mode {
        rgb(0x424c60)
    } else {
        rgb(0x606b80)
    };
    let fill = if on { accent } else { off };
    let ink = mixer::contrast_ink(fill);
    gallery::glass(ui, rect, 13, hover, Some(fill));
    let rim = if hover {
        ui.visuals().text_color()
    } else {
        ink.gamma_multiply(0.45)
    };
    let p = ui.painter();
    p.rect_stroke(rect, 13, Stroke::new(1_f32, rim), StrokeKind::Inside);
    let knob = rect.left_center() + vec2(if on { rect.width() - 13. } else { 13. }, 0.);
    p.circle_filled(knob + vec2(0., 1.), 10.5, Color32::from_black_alpha(65));
    p.circle_filled(knob, 9.5, Color32::WHITE);
    p.text(
        rect.center() + vec2(if on { -10. } else { 10. }, 0.),
        Align2::CENTER_CENTER,
        match (de, on) {
            (true, true) => "Ein",
            (true, false) => "Aus",
            (false, true) => "On",
            (false, false) => "Off",
        },
        FontId::new(12., heading_family()),
        ink,
    );
}

pub(super) fn toggle(
    ui: &mut Ui,
    value: &mut bool,
    title: &str,
    detail: &str,
    wide: bool,
) -> Response {
    switch_row(ui, value, title, detail, wide, false)
}

pub(super) fn switch_row(
    ui: &mut Ui,
    value: &mut bool,
    title: &str,
    detail: &str,
    wide: bool,
    de: bool,
) -> Response {
    let width = if wide {
        ui.available_width()
    } else if title.is_empty() {
        68.
    } else {
        164.
    };
    let pad = if wide { 12. } else { 0. };
    let text_width = (width - 68. - 2. * pad - 10.).max(1.);
    let caption = ui.painter().layout(
        detail.into(),
        FontId::proportional(12.),
        settings::muted(ui),
        text_width,
    );
    let h = if !wide {
        30.
    } else if detail.is_empty() {
        44.
    } else {
        39. + caption.size().y
    };
    let (rect, mut response) = ui.allocate_exact_size(vec2(width, h), Sense::click());
    if response.clicked() {
        *value = !*value;
        response.mark_changed();
    }
    response.widget_info(|| {
        WidgetInfo::selected(
            WidgetType::Checkbox,
            ui.is_enabled(),
            *value,
            if title.is_empty() {
                "Automatic routing"
            } else {
                title
            },
        )
    });
    let hover = response.hovered() || response.has_focus();
    if wide {
        let base = settings::surface(ui);
        let tint = if *value {
            ui.visuals().selection.bg_fill
        } else {
            themes::volume_rail(themes::current(ui))
        };
        let fill = base.lerp_to_gamma(
            tint,
            if hover {
                0.19
            } else if *value {
                0.095
            } else {
                0.055
            },
        );
        gallery::glass(ui, rect, 10, hover, Some(fill));
        ui.painter().rect_stroke(
            rect,
            10,
            Stroke::new(
                1_f32,
                fill.lerp_to_gamma(tint, if hover { 0.75 } else { 0.32 }),
            ),
            StrokeKind::Inside,
        );
    }
    if !title.is_empty() {
        let pos = rect.left_center()
            + vec2(
                pad,
                if detail.is_empty() {
                    0.
                } else {
                    -(caption.size().y + 4.) / 2.
                },
            );
        ui.painter().text(
            pos,
            Align2::LEFT_CENTER,
            title,
            FontId::new(13., heading_family()),
            ui.visuals().strong_text_color(),
        );
        if !detail.is_empty() {
            ui.painter()
                .galley(pos + vec2(0., 12.), caption, settings::muted(ui));
        }
    }
    let pill = Rect::from_center_size(rect.right_center() - vec2(pad + 34., 0.), vec2(68., 26.));
    paint_switch(ui, pill, *value, hover, de);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

pub(super) fn selector(
    ui: &mut Ui,
    id: &str,
    width: f32,
    color: Color32,
    text: &str,
    options: impl FnOnce(&mut Ui),
) {
    let original = ui.style().clone();
    ui.allocate_ui_with_layout(
        vec2(width, 40.),
        Layout::left_to_right(Align::Center),
        |ui| {
            let rect = Rect::from_min_size(ui.max_rect().min, vec2(width, 40.));
            let hover = ui.rect_contains_pointer(rect);
            let fill = settings::surface(ui).lerp_to_gamma(color, if hover { 0.17 } else { 0.065 });
            gallery::glass(ui, rect, 11, hover, Some(fill));
            ui.painter().rect_stroke(
                rect,
                11,
                Stroke::new(
                    1_f32,
                    fill.lerp_to_gamma(color, if hover { 0.76 } else { 0.36 }),
                ),
                StrokeKind::Inside,
            );
            ui.spacing_mut().button_padding = vec2(14., 10.);
            ui.spacing_mut().interact_size.y = 40.;
            let widgets = &mut ui.visuals_mut().widgets;
            for state in [
                &mut widgets.inactive,
                &mut widgets.hovered,
                &mut widgets.active,
                &mut widgets.open,
            ] {
                state.weak_bg_fill = Color32::TRANSPARENT;
                state.bg_stroke = Stroke::NONE;
            }
            ComboBox::from_id_salt(id)
                .width(width)
                .truncate()
                .selected_text(text)
                .show_ui(ui, |ui| {
                    ui.set_style(original);
                    options(ui);
                })
                .response
                .on_hover_text(text);
        },
    );
}
pub(super) fn level_bar(ui: &Ui, rail: Rect, level: f32, col: Color32) {
    let p = ui.painter();
    let base = settings::surface(ui);
    let radius = (rail.height() * 0.5).round() as u8;
    p.rect_filled(
        rail,
        radius,
        base.lerp_to_gamma(themes::volume_rail(themes::current(ui)), 0.50),
    );
    let mut bar = rail;
    bar.set_width(rail.width() * level.clamp(0., 1.));
    if bar.width() > 0. {
        p.rect_filled(bar, radius, col);
        if bar.width() > 6. {
            p.line_segment(
                [
                    bar.left_top() + vec2(3., 2.),
                    bar.right_top() + vec2(-3., 2.),
                ],
                Stroke::new(1_f32, Color32::from_white_alpha(85)),
            );
        }
    }
    for i in 1..10 {
        let x = rail.left() + rail.width() * i as f32 / 10.;
        p.vline(
            x,
            rail.y_range(),
            Stroke::new(1_f32, base.gamma_multiply(0.6)),
        );
    }
}

pub(super) fn recording_track(
    ui: &mut Ui,
    a: &mut TrackSpec,
    icons: &mut HashMap<String, usize>,
    devices: &[AudioDevice],
    stats: &EngineStats,
    i: usize,
    running: bool,
    mute: bool,
    de: bool,
) -> bool {
    let t = |a, b| if de { b } else { a };
    let mut remove = false;
    let tint = editor::track_color(&a.name, icons);
    gallery::channel_card(ui, tint, false, false, |ui| {
        ui.spacing_mut().item_spacing.y = 9.;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.;
            editor::picker(ui, &a.name, icons);
            let old = a.name.clone();
            let w = (ui.available_width() - 237.).clamp(70., 345.);
            if ui
                .add(
                    TextEdit::singleline(&mut a.name)
                        .desired_width(w)
                        .margin(vec2(8., 6.)),
                )
                .changed()
            {
                if let Some(v) = icons.get(&old).copied() {
                    icons.insert(a.name.clone(), v);
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                remove = art::button(
                    ui,
                    art::Icon::Close,
                    "",
                    t("Remove track", "Spur entfernen"),
                    false,
                )
                .clicked();
                ui.monospace(format!("{:3} %", a.volume));
                ui.spacing_mut().slider_width = (ui.available_width() - 12.).clamp(70., 210.);
                ui.visuals_mut().selection.bg_fill = tint;
                themes::volume_slider(ui, Slider::new(&mut a.volume, 0..=200).show_value(false));
            });
        });
        let source = match &a.source {
            TrackSource::Device { device_id } | TrackSource::Input { device_id } => devices
                .iter()
                .find(|d| &d.id == device_id)
                .map(|d| d.name.as_str())
                .unwrap_or(t("Disconnected", "Getrennt")),
            TrackSource::Mic => t("Default microphone", "Standardmikrofon"),
            TrackSource::System => t("System audio", "Systemaudio"),
            _ => "Apps",
        };

        selector(
            ui,
            "track-source",
            ui.available_width(),
            tint,
            source,
            |ui| {
                ui.selectable_value(
                    &mut a.source,
                    TrackSource::System,
                    t("System audio", "Systemaudio"),
                );
                ui.selectable_value(
                    &mut a.source,
                    TrackSource::Mic,
                    t("Default microphone", "Standardmikrofon"),
                );
                for d in devices {
                    let src = if d.kind == "capture" {
                        TrackSource::Input {
                            device_id: d.id.clone(),
                        }
                    } else {
                        TrackSource::Device {
                            device_id: d.id.clone(),
                        }
                    };
                    ui.selectable_value(&mut a.source, src, &d.name);
                }
            },
        );

        let mic = matches!(a.source, TrackSource::Input { .. } | TrackSource::Mic);
        let health = stats
            .track_health
            .get(i)
            .filter(|h| running && h.source == a.source);
        let error = health.and_then(|h| h.error.lock().clone());
        let muted_track = (mic && mute) || a.volume == 0;
        let level = if muted_track || error.is_some() {
            -60.0
        } else {
            health.map_or(-60.0, |h| h.db())
        };
        let enabled = health.is_some() && !muted_track && error.is_none();
        let id = ui.make_persistent_id(("track-meter", i));
        let displayed = ui.data_mut(|d| {
            d.get_temp_mut_or_default::<Meter>(id).update(
                Instant::now(),
                (level + 60.) / 60.,
                enabled,
            )
        });
        let level = displayed * 60. - 60.;
        if health.is_some() {
            ui.ctx()
                .request_repaint_after(Duration::from_millis(if displayed > 0. { 25 } else { 50 }));
        }
        let text = if !running {
            t("Stopped", "Gestoppt").into()
        } else if error.is_some() {
            t("Retrying", "Neustart").into()
        } else if muted_track {
            t("Muted", "Stumm").into()
        } else if health.is_none() {
            t("Starting", "Startet").into()
        } else if level <= -60. {
            t("Silent", "Stille").into()
        } else {
            format!("{level:.0} dBFS")
        };

        ui.horizontal(|ui| {
            let (rail, _) = ui.allocate_exact_size(
                vec2((ui.available_width() - 102.).max(40.), 10.),
                Sense::hover(),
            );
            level_bar(ui, rail, displayed, tint);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let color = if level > -3. {
                    rgb(0xff6565)
                } else if level > -12. {
                    rgb(0xffb644)
                } else {
                    settings::muted(ui)
                };
                ui.label(RichText::new(text).size(12.).color(color));
            });
        });
        if let Some(msg) = error {
            ui.colored_label(ui.visuals().error_fg_color, msg);
        }
        if mic {
            switch_row(
                ui,
                &mut a.noise_suppression,
                t("Noise suppression", "Rauschunterdrückung"),
                "",
                true,
                de,
            );
        }
    });
    remove
}

pub(super) fn mix_button(ui: &mut Ui, label: &str, hint: &str, on: bool, tint: Color32) -> bool {
    let (r, response) = ui.allocate_exact_size(vec2(25., 24.), Sense::click());
    response.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, ui.is_enabled(), on, hint));
    let hover = response.hovered() || response.has_focus();
    let fill = if response.is_pointer_button_down_on() {
        settings::surface(ui).lerp_to_gamma(tint, 0.46)
    } else if on {
        tint
    } else {
        settings::surface(ui).lerp_to_gamma(tint, if hover { 0.24 } else { 0.08 })
    };
    gallery::glass(ui, r, 7, hover, Some(fill));
    ui.painter().rect_stroke(
        r,
        7,
        Stroke::new(
            1_f32,
            fill.lerp_to_gamma(tint, if hover { 0.9 } else { 0.45 }),
        ),
        StrokeKind::Inside,
    );
    ui.painter().text(
        r.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::new(12., heading_family()),
        if on {
            mixer::contrast_ink(tint)
        } else {
            ui.visuals().strong_text_color()
        },
    );
    response
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(hint)
        .clicked()
}

#[test]
fn track_cards_fit_and_keep_assignments() {
    let ctx = Context::default();
    setup_fonts(&ctx);
    let mut prefs = Pref::default();
    let stats = CaptureEngine::new().stats();
    let devices = [AudioDevice {
        id: "phones".into(),
        kind: "render".into(),
        name: "Headphones (Arctis Nova 7 Gen 2)".repeat(6),
        is_default: true,
    }];
    for (width, de) in [(450., true), (880., false)] {
        for theme in [
            themes::Theme::Slate,
            themes::Theme::Light,
            themes::Theme::Oled,
            themes::Theme::Midnight,
            themes::Theme::Aurora,
            themes::Theme::Sunset,
        ] {
            prefs.theme = theme;
            themes::Appearance::from_pref(&prefs).apply(&ctx);
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 800.))),
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        let max = ui.max_rect().right();
                        for (i, src) in [
                            TrackSource::Device {
                                device_id: "phones".into(),
                            },
                            TrackSource::Mic,
                        ]
                        .into_iter()
                        .enumerate()
                        {
                            let mut a = track("Custom track name ".repeat(5), src.clone());
                            ui.push_id(i, |ui| {
                                assert!(!recording_track(
                                    ui,
                                    &mut a,
                                    &mut prefs.icons,
                                    &devices,
                                    &stats,
                                    i,
                                    false,
                                    false,
                                    de
                                ));
                            });
                            assert_eq!(a.source, src);
                            assert_eq!(a.volume, 100);
                            assert!(
                                ui.min_rect().right() <= max + 1.,
                                "{:?} > {}",
                                ui.min_rect(),
                                max
                            );
                        }
                    });
                },
            );
        }
    }
}
