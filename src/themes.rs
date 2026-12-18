use super::*;
#[derive(Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Theme {
    #[default]
    Oled,
    Midnight,
    Aurora,
    Sunset,
    Light,
}
impl Theme {
    pub fn palette(self) -> (Color32, Color32, [u8; 3], Color32) {
        let (base, panel, accent, glow) = match self {
            Self::Oled => (0x000000, 0x101014, [141, 123, 255], 0x8d7bff),
            Self::Midnight => (0x080f22, 0x142444, [74, 134, 255], 0x9370ff),
            Self::Aurora => (0x031716, 0x0b302f, [23, 174, 144], 0x44a9ff),
            Self::Sunset => (0x200f1c, 0x412132, [232, 96, 98], 0xffac54),
            Self::Light => (0xf4f5f9, 0xffffff, [101, 87, 224], 0x9988ff),
        };
        (rgb(base), rgb(panel), accent, rgb(glow))
    }
    pub fn bar(self) -> Color32 {
        if self == Self::Light {
            Color32::WHITE
        } else {
            self.palette().0
        }
    }
    pub fn apply(self, v: &mut Visuals) {
        let (base, panel, _, _) = self.palette();
        v.panel_fill = base;
        if matches!(self, Self::Oled | Self::Light) {
            return;
        }
        let raised = panel.lerp_to_gamma(Color32::WHITE, 0.07);
        v.window_fill = panel;
        v.extreme_bg_color = base;
        v.faint_bg_color = panel;
        v.widgets.noninteractive.bg_stroke.color = raised;
        v.widgets.inactive.bg_fill = panel;
        v.widgets.inactive.weak_bg_fill = panel;
        v.widgets.hovered.bg_fill = raised;
        v.widgets.hovered.weak_bg_fill = raised;
        v.widgets.active.weak_bg_fill = raised;
        v.widgets.noninteractive.bg_fill = raised;
    }
}
pub fn current(ui: &Ui) -> Theme {
    ui.ctx()
        .data(|d| d.get_temp(Id::new("palette")).unwrap_or_default())
}
pub fn picker(ui: &mut Ui, p: &mut Pref) {
    let gap = 10.;
    let w = ((ui.available_width() - 4. * gap) / 5.).floor();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for (theme, name) in [
            (Theme::Oled, "OLED"),
            (Theme::Midnight, "Midnight"),
            (Theme::Aurora, "Aurora"),
            (Theme::Sunset, "Sunset"),
            (Theme::Light, if p.de { "Hell" } else { "Light" }),
        ]
        .into_iter()
        {
            let (r, res) = ui.allocate_exact_size(vec2(w, 101.), Sense::click());
            if res.on_hover_cursor(CursorIcon::PointingHand).clicked() && p.theme != theme {
                select_theme(p, theme);
                ui.ctx().request_repaint();
            }
            let active = p.theme == theme;
            let (base, panel, default, glow) = theme.palette();
            let [a, b, c] = if active {
                p.accent
            } else {
                p.accents.get(&(theme as u8)).copied().unwrap_or(default)
            };
            let accent = Color32::from_rgb(a, b, c);
            let pen = ui.painter();
            pen.rect_filled(r, 10, base);
            let inner = r.shrink(10.);
            let rect = |x: f32, y: f32, width: f32, height: f32| {
                Rect::from_min_size(inner.min + vec2(x, y), vec2(width, height))
            };
            let iw = inner.width();
            pen.rect_filled(rect(0., 0., iw, 10.), 4, panel);
            pen.circle_filled(inner.min + vec2(6., 5.), 2.5, accent);
            pen.rect_filled(rect(iw - 22., 2., 19., 6.), 2, accent);
            for j in 0..2 {
                let cw = (iw - 5.) * 0.5;
                let x = j as f32 * (cw + 5.);
                pen.rect_filled(rect(x, 15., cw, 38.), 5, panel);
                let col = if j == 0 { accent } else { glow };
                pen.rect_filled(
                    rect(x + 3., 18., cw - 6., 21.),
                    3,
                    panel.lerp_to_gamma(col, 0.48),
                );
                pen.rect_filled(rect(x + 4., 44., cw * 0.54, 3.), 2, col);
            }
            let fg = if theme == Theme::Light {
                rgb(0x282838)
            } else {
                Color32::WHITE
            };
            pen.text(
                inner.left_bottom() - vec2(0., 1.),
                Align2::LEFT_BOTTOM,
                name,
                FontId::proportional(13.),
                fg,
            );
            if active {
                pen.circle_filled(inner.right_bottom() - vec2(6., 9.), 4., accent);
            }
            pen.rect_stroke(
                r,
                10,
                if active {
                    Stroke::new(2_f32, accent)
                } else {
                    settings::edge(ui)
                },
                StrokeKind::Inside,
            );
        }
    });
    ui.add_space(6.);
}

fn select_theme(p: &mut Pref, theme: Theme) {
    p.accents.insert(p.theme as u8, p.accent);
    p.theme = theme;
    p.accent = p
        .accents
        .get(&(theme as u8))
        .copied()
        .unwrap_or(theme.palette().2);
}
#[test]
fn restores_custom_accents_after_reload() {
    let mut p = Pref::default();
    p.accent = [12, 34, 56];
    for t in [Theme::Midnight, Theme::Aurora, Theme::Sunset, Theme::Light] {
        select_theme(&mut p, t);
        assert_eq!(p.accent, t.palette().2);
        p.accent = [t as u8, 22, 33];
    }
    let mut restored: Pref = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
    select_theme(&mut restored, Theme::Oled);
    assert_eq!(restored.accent, [12, 34, 56]);
    select_theme(&mut restored, Theme::Aurora);
    assert_eq!(restored.accent, [Theme::Aurora as u8, 22, 33]);
}
