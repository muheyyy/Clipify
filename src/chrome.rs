use super::*;
pub fn panel(ctx: &Context, theme: themes::Theme, x: i8, y: i8) -> Frame {
    let (base, surface, _, _) = theme.palette();
    let fill = match theme {
        themes::Theme::Light => rgb(0xf5f6fb),
        themes::Theme::Oled => base,
        _ => base.lerp_to_gamma(surface, 0.62),
    };
    Frame::new()
        .fill(fill)
        .stroke(ctx.style().visuals.widgets.noninteractive.bg_stroke)
        .corner_radius(18)
        .outer_margin(Margin {
            left: 0,
            top: 2,
            right: 10,
            bottom: 10,
        })
        .inner_margin(Margin::symmetric(x, y))
}
fn item(ui: &mut Ui, index: usize, title: &str, active: bool, dot: bool) -> bool {
    let (r, response) = ui.allocate_exact_size(vec2(42., 42.), Sense::click());
    let accent = ui.visuals().selection.bg_fill;
    let pen = ui.painter();
    if active || response.hovered() {
        pen.rect_filled(
            r,
            13,
            accent.gamma_multiply(if active { 0.14 } else { 0.08 }),
        );
    }
    if active {
        pen.rect_stroke(r, 13, Stroke::new(1.7_f32, accent), StrokeKind::Inside);
    }
    if index==3 {
        mixer::icon(ui,r.center(),26.);
    }else{
    settings::symbol(
        ui,
        index,
        r.center(),
        if active { accent } else { settings::muted(ui) },
    );
    }
    if dot {
        pen.circle_filled(r.right_top() + vec2(-6., 6.), 3.5, rgb(0xff5774));
    }
    response
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(title)
        .clicked()
}
pub fn rail(app: &mut App, ctx: &Context) {
    let de = app.p.de;
    SidePanel::left("primary")
        .exact_width(60.)
        .resizable(false)
        .show_separator_line(false)
        .frame(
            Frame::new()
                .fill(app.p.theme.bar())
                .inner_margin(Margin::symmetric(9, 6)),
        )
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing.y = 6.;
            if item(
                ui,
                6,
                if app.editor.is_some() {
                    "Editor"
                } else {
                    "Clips"
                },
                !app.settings && !app.stars,
                false,
            ) {
                app.settings = false;
                app.stars = false;
            }
            if app.editor.is_none()
                && item(
                    ui,
                    7,
                    if de { "Favoriten" } else { "Favorites" },
                    !app.settings && app.stars,
                    false,
                )
            {
                app.settings = false;
                app.stars = true;
            }
            if item(ui, 3, "Clipify Mixer · Experimental", false, false) {
                app.mixer_setup.refresh_devices();
                if let Err(e) = std::env::current_exe().and_then(|path| {
                    let mut cmd=std::process::Command::new(path);
                    cmd.arg("--mixer");
                    if app.p.streammix.opted_in {cmd.arg("--setup");}
                    cmd.spawn()
                }) {
                    app.notice = e.to_string();
                }
            }
            ui.with_layout(Layout::bottom_up(Align::Center), |ui| {
                ui.add_space(6.);
                if item(
                    ui,
                    2,
                    if de { "Einstellungen" } else { "Settings" },
                    app.settings,
                    app.p.setup_pending != 0,
                ) {
                    app.settings = !app.settings;
                    app.filter.clear();
                }
                ui.separator();
                if item(
                    ui,
                    5,
                    if de { "Clip-Ordner" } else { "Clips folder" },
                    false,
                    false,
                ) {
                    if let Err(e) = open_folder(&app.p.cfg.output_dir) {
                        app.notice = e;
                    }
                }
            });
        });
}
