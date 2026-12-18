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
    let color = if accent {
        Color32::WHITE
    } else {
        ui.visuals().text_color()
    };
    let bg = if accent {
        ui.visuals().selection.bg_fill
    } else if b.hovered() {
        ui.visuals().widgets.hovered.weak_bg_fill
    } else if !label.is_empty() {
        ui.visuals().widgets.inactive.weak_bg_fill
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(r, 7, bg);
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
