use super::*;
use std::path::Path;
use windows::{
    core::HSTRING,
    Win32::{System::Com::*, UI::Shell::*},
};

fn recycle(path: &Path) -> Result<(), String> {
    if !path.is_absolute() || !path.is_file() {
        return Err("Clip unavailable".into());
    }
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED)
            .ok()
            .map_err(|e| e.to_string())?;
        // Shell parsing requires backslashes, even though fs accepts mixed paths.
        let normalized: PathBuf = path.components().collect();
        let path = normalized.as_path();
        let result = (|| -> windows::core::Result<bool> {
            let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER)?;
            op.SetOperationFlags(FOFX_RECYCLEONDELETE | FOF_NO_UI | FOFX_EARLYFAILURE)?;
            let edits = path.with_extension("mp4.clipify.json");
            for file in [path, edits.as_path()] {
                if file != path
                    && (path
                        .extension()
                        .is_none_or(|x| !x.eq_ignore_ascii_case("mp4"))
                        || !file.is_file())
                {
                    continue;
                }
                let item: IShellItem =
                    SHCreateItemFromParsingName(&HSTRING::from(file.as_os_str()), None)?;
                op.DeleteItem(&item, None)?;
            }
            op.PerformOperations()?;
            Ok(!op.GetAnyOperationsAborted()?.as_bool() && !path.exists())
        })();
        CoUninitialize();
        match result {
            Ok(true) => Ok(()),
            Ok(false) => Err("Windows cancelled the operation".into()),
            Err(e) => Err(e.to_string()),
        }
    }
}
pub fn confirm(app: &mut App, ctx: &Context) {
    let Some(c) = app.pending_delete.clone() else {
        return;
    };
    let t = |a, b| if app.p.de { b } else { a };
    let mut cancel = false;
    let mut yes = false;
    let dialog = Modal::new(Id::new("recycle")).show(ctx, |ui| {
        ui.set_width(365.);
        ui.heading(t(
            "Move clip to Recycle Bin?",
            "Clip in den Papierkorb verschieben?",
        ));
        ui.add_space(6.);
        ui.strong(&c.file_name);
        ui.weak(t(
            "The video and its saved edits will be moved together.",
            "Video und gespeicherte Änderungen werden zusammen verschoben.",
        ));
        ui.add_space(12.);
        ui.horizontal(|ui| {
            cancel = ui.button(t("Cancel", "Abbrechen")).clicked();
            yes = ui
                .add(
                    Button::new(
                        RichText::new(t("Move to Recycle Bin", "In den Papierkorb"))
                            .color(Color32::WHITE),
                    )
                    .fill(rgb(0xc13650)),
                )
                .clicked();
        });
    });
    if cancel || dialog.should_close() || yes {
        app.pending_delete = None;
    }
    if yes {
        app.deleting.insert(c.path.clone());
        let out = app.events.clone();
        let ctx = ctx.clone();
        thread::spawn(move || {
            let path = Path::new(&c.path);
            let result = if fs::metadata(path).is_ok_and(|m| m.len() == c.size_bytes) {
                recycle(path)
            } else {
                Err("File changed".into())
            };
            let _ = out.send(Event::Recycled(c.path, result));
            ctx.request_repaint();
        });
    }
}
pub fn glow(ui: &Ui) {
    let r = ui.max_rect();
    let tint = ui.visuals().selection.bg_fill;
    let theme = themes::current(ui);
    let mut mesh = Mesh::default();
    for (y, v) in [
        (0., [0.0, 0.0, 0.0, 0.0]),
        (0.18, [0.0, 0.1, 0.045, 0.0]),
        (0.55, [0., 0., 0., 0.]),
    ] {
        for (x, a) in [0., 0.34, 0.69, 1.].into_iter().zip(v) {
            mesh.colored_vertex(
                r.min + r.size() * vec2(x, y),
                (if x > 0.6 && theme != themes::Theme::Oled {
                    theme.palette().3
                } else {
                    tint
                })
                .gamma_multiply(if ui.visuals().dark_mode { a } else { a * 0.52 }),
            );
        }
    }
    for i in [0, 1, 2, 4, 5, 6] {
        mesh.add_triangle(i, i + 1, i + 4);
        mesh.add_triangle(i + 1, i + 4, i + 5);
    }
    ui.painter().add(Shape::mesh(mesh));
}
// Reserve the background before laying out controls so the sheen follows
// the measured card size without intercepting clicks or covering text.
pub fn channel_card(ui: &mut Ui, tint: Color32, compact: bool, selected: bool,
                    body: impl FnOnce(&mut Ui)) -> Response {
    let radius = if compact { 10 } else { 18 };
    let base = settings::surface(ui);
    let bg = ui.painter().add(Shape::Noop);
    let card = Frame::new()
        .corner_radius(radius)
        .inner_margin(if compact { Margin::symmetric(7, 0) } else { Margin::same(16) })
        .stroke(Stroke::new(1.0_f32, base.lerp_to_gamma(tint, if selected { 0.94 } else if compact { 0.48 } else { 0.33 })))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            body(ui);
        }).response;
    let r = card.rect.shrink(0.5);
    let mut mesh = Mesh::default();
    let rad = (radius as f32).min(r.height()*0.5);
    let peak = if selected { 0.32 } else if compact { 0.18 } else { 0.23 };
    for j in 0..=24 {
        let t = j as f32 / 24.;
        let y = (1. - (t*std::f32::consts::PI).cos()) / 2.;
        let dy = (rad - y.min(1.-y)*r.height()).max(0.);
        let inset = rad - (rad*rad-dy*dy).max(0.).sqrt();
        for x in [0_f32,1.] {
            let shine = (1.-y).powi(4)*(1.-x*0.8);
            let fill = base.lerp_to_gamma(tint,0.018 + peak*shine)
                .lerp_to_gamma(Color32::WHITE,0.045*(1.-y).powi(3));
            mesh.colored_vertex(pos2(r.left()+inset+x*(r.width()-2.*inset),r.top()+r.height()*y),fill);
        }
        if j>0 {
            let i=j*2;
            mesh.add_triangle(i-2,i-1,i);
            mesh.add_triangle(i-1,i+1,i);
        }
    }
    ui.painter().set(bg, Shape::mesh(mesh));
    ui.painter().hline(r.left()+rad..=r.right()-rad,r.top()+1.,Stroke::new(1_f32,Color32::from_white_alpha(30)));
    card
}

pub fn glass(ui: &Ui, r: Rect, radius: u8, hover: bool, fill: Option<Color32>) {
    let dark = ui.visuals().dark_mode;
    let base = fill.unwrap_or_else(|| {
        if dark {
            let [red, green, blue, _] = themes::current(ui).palette().1.to_array();
            Color32::from_rgba_unmultiplied(red, green, blue, if hover { 205 } else { 158 })
        } else {
            Color32::from_white_alpha(180)
        }
    });
    let p = ui.painter();
    p.rect_filled(r, radius, base);
    if dark {
        let mut shine = Mesh::default();
        for j in 0..=16 {
            let y = j as f32 / 16.;
            let dy = (radius as f32 - y.min(1. - y) * r.height()).max(0.);
            let inset = radius as f32 - ((radius as f32).powi(2) - dy * dy).max(0.).sqrt() + 1.;
            for side in [0., 1.] {
                let x = if side == 0. {
                    r.left() + inset
                } else {
                    r.right() - inset
                };
                let a = ((1. - y).powi(3) * (1. - side * 0.68) * 0.065 + 0.006) * 255.;
                shine.colored_vertex(
                    pos2(x, r.top() + r.height() * y),
                    Color32::from_rgba_premultiplied(a as u8, a as u8, (a * 1.25) as u8, a as u8),
                );
            }
            if j > 0 {
                let i = j * 2;
                shine.add_triangle(i - 2, i - 1, i);
                shine.add_triangle(i - 1, i + 1, i);
            }
        }
        p.add(Shape::mesh(shine));
    }
    let border = if dark {
        Color32::from_white_alpha(if hover { 45 } else { 15 })
    } else {
        Color32::from_black_alpha(30)
    };
    p.rect_stroke(r, radius, Stroke::new(1_f32, border), StrokeKind::Inside);
    let a = r.left_top() + vec2(radius as f32, 0.5);
    p.hline(
        a.x..=r.right() - radius as f32,
        a.y,
        Stroke::new(
            1_f32,
            Color32::from_white_alpha(if hover { 28 } else { 10 }),
        ),
    );
}
fn trash(ui: &Ui, r: Rect, hover: bool) {
    let p = ui.painter();
    let o = r.center();
    p.rect(
        r,
        10,
        if hover {
            rgb(0xc7334c)
        } else {
            Color32::from_black_alpha(173)
        },
        Stroke::new(1_f32, Color32::from_white_alpha(55)),
        StrokeKind::Inside,
    );
    let s = Stroke::new(1.45_f32, Color32::WHITE);
    let line = |pts: &[(f32, f32)]| {
        p.add(Shape::line(
            pts.iter().map(|&(x, y)| o + vec2(x, y)).collect(),
            s,
        ));
    };
    line(&[(-7., -4.), (7., -4.)]);
    line(&[(-2.5, -4.), (-2.5, -6.5), (2.5, -6.5), (2.5, -4.)]);
    line(&[
        (-5.4, -3.),
        (-4.6, 6.),
        (-3.5, 7.),
        (3.5, 7.),
        (4.6, 6.),
        (5.4, -3.),
    ]);
    for x in [-1.7, 1.7] {
        line(&[(x, -1.5), (x, 4.)]);
    }
}
pub enum Action {
    Open,
    Delete,
    Star,
    None,
}
pub fn card(
    ui: &mut Ui,
    w: f32,
    c: &ClipMetadata,
    p: &Pref,
    tex: Option<&TextureHandle>,
    deleting: bool,
) -> Action {
    let t = |a, b| if p.de { b } else { a };
    let radius = p.round.saturating_add(10);
    let h = (w * 0.5625).round();
    let (r, _) = ui.allocate_exact_size(
        vec2(w, h + if p.details { 83. } else { 0. }),
        Sense::hover(),
    );
    if !ui.is_rect_visible(r) {
        return Action::None;
    }
    let thumb = Rect::from_min_size(r.min, vec2(w, h));
    let del = Rect::from_center_size(thumb.right_top() + vec2(-26., 26.), vec2(32., 32.));
    let fav = Rect::from_center_size(
        if p.details {
            r.right_bottom() - vec2(28., 42.)
        } else {
            r.min + vec2(26., 26.)
        },
        vec2(32., 32.),
    );
    let id = ui.id().with(&c.path);
    let body = ui
        .interact(r, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let remove = ui
        .interact(del, id.with("delete"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(t("Delete clip", "Clip löschen"));
    let star = ui
        .interact(fav, id.with("star"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(t("Favorite", "Favorit"));
    let hover = body.hovered() && !remove.hovered() && !star.hovered();
    let painter = ui.painter().clone();
    let accent = ui.visuals().selection.bg_fill;
    glass(ui, r, radius, hover, None);
    let corners = CornerRadius {
        nw: radius,
        ne: radius,
        sw: if p.details { 0 } else { radius },
        se: if p.details { 0 } else { radius },
    };
    painter.rect_filled(thumb, corners, Color32::BLACK);
    if let Some(tex) = tex {
        Image::new(tex).corner_radius(corners).paint_at(ui, thumb);
    }
    if hover {
        painter.rect_filled(thumb, corners, Color32::from_black_alpha(45));
        painter.circle_filled(thumb.center(), 21., Color32::from_black_alpha(180));
        art::draw(ui, Icon::Play, thumb.center(), Color32::WHITE);
    }
    let len = c.duration_seconds.round() as u32;
    let badge = Rect::from_center_size(thumb.right_bottom() - vec2(37., 22.), vec2(54., 24.));
    painter.rect_filled(badge, 7, Color32::from_black_alpha(192));
    painter.text(
        badge.center(),
        Align2::CENTER_CENTER,
        format!("{}:{:02}", len / 60, len % 60),
        FontId::proportional(12.),
        Color32::WHITE,
    );
    if p.details {
        let mut tint = Mesh::default();
        let origin = thumb.left_bottom();
        for (x, y, k) in [
            (0., 0., 0.17),
            (1., 0., 0.04),
            (0., 0.78, 0.),
            (1., 0.78, 0.),
        ] {
            tint.colored_vertex(origin + vec2(w * x, 83. * y), accent.gamma_multiply(k));
        }
        tint.add_triangle(0, 1, 2);
        tint.add_triangle(1, 3, 2);
        painter.add(Shape::mesh(tint));
        let left = thumb.left_bottom() + vec2(15., 10.);
        let mut info = ui.new_child(
            UiBuilder::new()
                .max_rect(Rect::from_min_max(left, r.max - vec2(47., 5.)))
                .layout(Layout::top_down(Align::Min)),
        );
        info.spacing_mut().item_spacing.y = 5.;
        let muted = settings::muted(ui);
        let game = c
            .game
            .as_deref()
            .unwrap_or(t("Desktop capture", "Desktopaufnahme"));
        info.add(
            Label::new(
                RichText::new(game.to_uppercase())
                    .extra_letter_spacing(1.)
                    .size(10.)
                    .strong()
                    .color(if ui.visuals().dark_mode {
                        accent.lerp_to_gamma(Color32::WHITE, 0.44)
                    } else {
                        muted
                    }),
            )
            .truncate(),
        );
        info.add(Label::new(RichText::new(&c.title).font(FontId::new(15.,medium_family()))).truncate());
        info.add(
            Label::new(
                RichText::new(format!(
                    "{}p  ·  {} fps  ·  {:.1} MB",
                    c.height,
                    c.fps,
                    c.size_bytes as f32 / 1e6
                ))
                .size(12.)
                .color(muted),
            )
            .truncate(),
        );
    }
    painter.rect_stroke(
        r,
        radius,
        Stroke::new(
            1_f32,
            if hover {
                accent
            } else {
                settings::edge(ui).color
            },
        ),
        StrokeKind::Inside,
    );
    if !p.details || star.hovered() {
        painter.rect_filled(fav, 9, Color32::from_black_alpha(145));
    }
    art::draw(
        ui,
        Icon::Star,
        fav.center(),
        if p.stars.contains(&c.path) {
            rgb(0xffc867)
        } else if star.hovered() || !p.details {
            Color32::WHITE
        } else {
            settings::muted(ui)
        },
    );
    trash(ui, del, remove.hovered());
    if deleting {
        painter.rect_filled(r, radius, Color32::from_black_alpha(165));
        return Action::None;
    }
    if remove.clicked() {
        Action::Delete
    } else if star.clicked() {
        Action::Star
    } else if body.clicked() {
        Action::Open
    } else {
        Action::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "Uses the Windows Recycle Bin for two disposable fixtures"]
    fn recycle_fixture() {
        let dir = std::env::temp_dir().join(format!(
            "Clipify-UI-{}",
            chrono::Local::now().timestamp_micros()
        ));
        fs::create_dir(&dir).unwrap();
        let file = dir.join("Test ü.mp4");
        let side = file.with_extension("mp4.clipify.json");
        fs::write(&file, b"disposable test").unwrap();
        fs::write(&side, b"{}").unwrap();
        let other = dir.join("unrelated.txt");
        fs::write(&other, b"other").unwrap();
        let mixed = dir.join("Nested/Folder").join("Test ü.mp4");
        fs::create_dir_all(mixed.parent().unwrap()).unwrap();
        fs::write(&mixed, b"temporary").unwrap();
        recycle(&mixed).unwrap();
        assert!(!mixed.exists());
        fs::remove_dir(mixed.parent().unwrap()).unwrap();
        fs::remove_dir(dir.join("Nested")).unwrap();
        recycle(&file).unwrap();
        assert!(!file.exists() && !side.exists());
        assert_eq!(fs::read(&other).unwrap(), b"other");
        fs::remove_file(other).unwrap();
        fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn card_actions() {
        let ctx = Context::default();
        setup_fonts(&ctx);
        let c = ClipMetadata {
            id: "1".into(),
            path: "test.mp4".into(),
            title: "test".into(),
            file_name: "test.mp4".into(),
            size_bytes: 0,
            created_unix_ms: 0,
            width: 1920,
            height: 1080,
            fps: 60,
            has_audio: false,
            game: None,
            thumbnail: None,
            favorite: false,
            tags: vec![],
            trim_start_seconds: 0.,
            trim_end_seconds: None,
            duration_seconds: 5.,
        };
        let draw = |pos: Pos2, pressed: bool| {
            let mut act = Action::None;
            let input = RawInput {
                events: vec![
                    eframe::egui::Event::PointerMoved(pos),
                    eframe::egui::Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ],
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    act = card(ui, 300., &c, &Pref::default(), None, false);
                });
            });
            act
        };
        let click = |pos| {
            draw(pos, false);
            draw(pos, true);
            draw(pos, false)
        };
        assert!(matches!(click(pos2(282., 34.)), Action::Delete));
        assert!(matches!(click(pos2(145., 80.)), Action::Open));
        assert!(matches!(click(pos2(280., 218.)), Action::Star));
    }
}
