use super::*;
#[derive(Clone, Copy)]
pub enum Icon {
    Play,
    Pause,
    Reset,
    Folder,
    Star,
    Export,
    Back,
    Forward,
    In,
    Out,
    Game,
    Grip,
    Scissors,
    Close,
    Save,
}
pub fn draw(ui: &Ui, k: Icon, o: Pos2, c: Color32) {
    let p = ui.painter();
    let s = Stroke::new(1.55_f32, c);
    let xy = |x, y| o + vec2(x, y);
    let line = |pts: &[(f32, f32)]| {
        p.add(Shape::line(pts.iter().map(|&(x, y)| xy(x, y)).collect(), s));
    };
    match k {
        Icon::Play => {
            p.add(Shape::convex_polygon(
                vec![xy(-5., -7.), xy(7., 0.), xy(-5., 7.)],
                c,
                Stroke::NONE,
            ));
        }
        Icon::Pause => {
            for x in [-3., 3.] {
                p.rect_filled(Rect::from_center_size(xy(x, 0.), vec2(3.5, 13.)), 1, c);
            }
        }
        Icon::Reset => {
            let pts = (0..23)
                .map(|i| {
                    let a = -2.32 + i as f32 * 0.238;
                    xy(a.cos() * 6.5, a.sin() * 6.5)
                })
                .collect();
            p.add(Shape::line(pts, s));
            line(&[(-6., -8.), (-5., -3.), (0., -4.)]);
        }
        Icon::Folder => settings::symbol(ui, 5, o, c),
        Icon::Star => settings::symbol(ui, 7, o, c),
        Icon::Export => {
            line(&[(0., -8.), (0., 3.)]);
            line(&[(-4., -1.), (0., 3.), (4., -1.)]);
            line(&[(-7., 3.), (-7., 7.), (7., 7.), (7., 3.)]);
        }
        Icon::Forward => line(&[(-3., -6.), (3., 0.), (-3., 6.)]),
        Icon::Back => line(&[(3., -6.), (-3., 0.), (3., 6.)]),
        Icon::In | Icon::Out => {
            let f = if matches!(k, Icon::In) { 1. } else { -1. };
            line(&[(0., -7.), (-5. * f, -7.), (-5. * f, 7.), (0., 7.)]);
            line(&[(-1. * f, 0.), (7. * f, 0.)]);
        }
        Icon::Game => {
            line(&[
                (-6., -5.),
                (6., -5.),
                (8., -3.),
                (10., 5.),
                (8., 7.),
                (4., 4.),
                (-4., 4.),
                (-8., 7.),
                (-10., 5.),
                (-8., -3.),
                (-6., -5.),
            ]);
            line(&[(-6., 0.), (-2., 0.)]);
            line(&[(-4., -2.), (-4., 2.)]);
            for x in [3., 6.] {
                p.circle_filled(xy(x, x - 4.5), 1., c);
            }
        }
        Icon::Grip => {
            for x in [-2., 2.] {
                for y in [-5., 0., 5.] {
                    p.circle_filled(xy(x, y), 1.25, c);
                }
            }
        }
        Icon::Scissors => {
            for y in [-5., 5.] {
                p.circle_stroke(xy(-5., y), 2.5, s);
                line(&[(-3., y * 0.7), (7., -y * 1.3)]);
            }
        }
        Icon::Close => {
            line(&[(-5., -5.), (5., 5.)]);
            line(&[(-5., 5.), (5., -5.)]);
        }
        Icon::Save => {
            p.circle_filled(o, 4., c);
        }
    }
}
// Keep hit boxes stable while changing the surface on hover, press and focus.
pub(super) fn surface(ui: &Ui, r: Rect, response: &Response, accent: bool) -> Color32 {
    let tint = ui.visuals().selection.bg_fill;
    let base = settings::surface(ui);
    let hover = response.hovered() || response.has_focus();
    let down = response.is_pointer_button_down_on();
    let fill = if !ui.is_enabled() {
        base.lerp_to_gamma(settings::muted(ui), 0.10)
    } else if accent {
        if down {
            tint.lerp_to_gamma(Color32::BLACK, 0.16)
        } else if hover {
            tint.lerp_to_gamma(Color32::WHITE, 0.12)
        } else {
            tint
        }
    } else {
        base.lerp_to_gamma(
            if hover || down {
                tint
            } else {
                themes::volume_rail(themes::current(ui))
            },
            if down {
                0.32
            } else if hover {
                0.20
            } else {
                0.13
            },
        )
    };
    gallery::glass(ui, r, 9, hover, Some(fill));
    let border = if response.has_focus() {
        ui.visuals().strong_text_color()
    } else if hover && !accent {
        fill.lerp_to_gamma(tint, 0.75)
    } else {
        fill.lerp_to_gamma(ui.visuals().text_color(), if accent { 0.29 } else { 0.18 })
    };
    ui.painter()
        .rect_stroke(r, 9, Stroke::new(1_f32, border), StrokeKind::Inside);
    if !ui.is_enabled() {
        settings::muted(ui)
    } else if accent {
        mixer::contrast_ink(fill)
    } else {
        ui.visuals().text_color()
    }
}

pub(super) fn text_button(ui: &mut Ui, label: &str, accent: bool) -> Response {
    let galley =
        ui.painter()
            .layout_no_wrap(label.to_string(), FontId::proportional(13.), Color32::WHITE);
    let size = vec2(galley.size().x + 20., 30.);
    let (r, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), label));
    let ink = surface(ui, r, &response, accent);
    ui.painter()
        .galley_with_override_text_color(r.center() - galley.size() * 0.5, galley, ink);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn button(ui: &mut Ui, k: Icon, label: &str, tip: &str, accent: bool) -> Response {
    let text =
        ui.painter()
            .layout_no_wrap(label.to_string(), FontId::proportional(13.), Color32::WHITE);
    let w = if label.is_empty() {
        32.
    } else {
        text.size().x + 43.
    };
    let (r, b) = ui.allocate_exact_size(vec2(w, 32.), Sense::click());
    b.widget_info(|| {
        WidgetInfo::labeled(
            WidgetType::Button,
            ui.is_enabled(),
            if label.is_empty() { tip } else { label },
        )
    });
    let color = surface(ui, r, &b, accent);
    draw(ui, k, r.left_center() + vec2(16., 0.), color);
    if !label.is_empty() {
        ui.painter().galley_with_override_text_color(
            r.left_center() + vec2(31., -text.size().y * 0.5),
            text,
            color,
        );
    }
    b.on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(tip)
}
