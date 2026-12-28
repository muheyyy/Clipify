use super::*;
#[derive(Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Theme {
    #[default]
    Oled,
    Midnight,
    Aurora,
    Sunset,
    Light,
    Slate,
}
impl Theme {
    pub fn palette(self) -> (Color32, Color32, [u8; 3], Color32) {
        let (base, panel, accent, glow) = match self {
            Self::Oled => (0x000000, 0x101014, [141, 123, 255], 0x8d7bff),
            Self::Midnight => (0x080f22, 0x142444, [74, 134, 255], 0x9370ff),
            Self::Aurora => (0x031716, 0x0b302f, [23, 174, 144], 0x44a9ff),
            Self::Sunset => (0x200f1c, 0x412132, [232, 96, 98], 0xffac54),
            Self::Light => (0xf4f5f9, 0xffffff, [101, 87, 224], 0x9988ff),
            Self::Slate => (0x11141d, 0x202431, [137, 147, 255], 0x64ceff),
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
pub(super) fn volume_rail(theme: Theme) -> Color32 {
    rgb(match theme {
        Theme::Oled => 0x686872,
        Theme::Midnight => 0x7183a5,
        Theme::Aurora => 0x628e89,
        Theme::Sunset => 0xa77b8d,
        Theme::Light => 0x818899,
        Theme::Slate => 0x79849e,
    })
}

pub fn volume_slider(ui: &mut Ui, slider: Slider<'_>) -> Response {
    // egui uses the inactive widget background for both the rail and thumb.
    // Limit this contrast adjustment to the slider, leaving buttons untouched.
    let style = ui.style().clone();
    let rail = volume_rail(current(ui));
    let thumb = if ui.visuals().dark_mode {
        Color32::WHITE
    } else {
        rgb(0x171b28)
    };
    ui.spacing_mut().slider_rail_height = 6.;
    let widgets = &mut ui.visuals_mut().widgets;
    widgets.inactive.bg_fill = rail;
    for state in [
        &mut widgets.inactive,
        &mut widgets.hovered,
        &mut widgets.active,
    ] {
        state.fg_stroke = Stroke::new(1.8_f32, thumb);
    }
    let response = ui.add(slider.trailing_fill(true));
    ui.set_style(style);
    response
}

#[test]
fn volume_rails_contrast_with_all_panels() {
    let luminance = |c: Color32| {
        let [r, g, b, _] = Rgba::from(c).to_array();
        0.2126 * r + 0.7152 * g + 0.0722 * b
    };
    for theme in [
        Theme::Oled,
        Theme::Midnight,
        Theme::Aurora,
        Theme::Sunset,
        Theme::Light,
        Theme::Slate,
    ] {
        let a = luminance(volume_rail(theme));
        let b = luminance(theme.palette().1);
        assert!((a.max(b) + 0.05) / (a.min(b) + 0.05) >= 3.);
    }
}

pub fn current(ui: &Ui) -> Theme {
    ui.ctx()
        .data(|d| d.get_temp(Id::new("palette")).unwrap_or_default())
}
pub fn picker(ui: &mut Ui, p: &mut Pref) {
    let gap = 6.;
    let w = ((ui.available_width() - 5. * gap) / 6.).floor();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for (theme, name) in [
            (Theme::Slate, "Slate"),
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
                FontId::proportional(if w < 90. { 11. } else { 13. }),
                fg,
            );
            if active && w >= 94. {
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

pub(super) fn select_theme(p: &mut Pref, theme: Theme) {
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

#[derive(Clone, Copy, PartialEq, Deserialize)]
pub(super) struct Appearance {
    pub theme: Theme,
    pub accent: [u8; 3],
    pub compact: bool,
    pub round: u8,
}

impl Appearance {
    pub fn from_pref(p: &Pref) -> Self {
        Self {
            theme: p.theme,
            accent: p.accent,
            compact: p.compact,
            round: p.round,
        }
    }
    pub fn apply(self, ctx: &Context) {
        let [r, g, b] = self.accent;
        let accent = Color32::from_rgb(r, g, b);
        let mut v = if self.theme == Theme::Light {
            Visuals::light()
        } else {
            Visuals::dark()
        };
        if self.theme != Theme::Light {
            v.panel_fill = Color32::BLACK;
            v.window_fill = rgb(0x0c0c0c);
            v.faint_bg_color = rgb(0x101010);
            v.widgets.noninteractive.bg_stroke.color = rgb(0x292929);
            v.widgets.hovered.weak_bg_fill = rgb(0x242424);
            v.widgets.hovered.bg_fill = rgb(0x303030);
            v.widgets.active.weak_bg_fill = rgb(0x323232);
            v.extreme_bg_color = Color32::BLACK;
            v.widgets.inactive.bg_fill = rgb(0x121212);
            v.widgets.inactive.fg_stroke.color = rgb(0xd0d5e0);
            v.widgets.noninteractive.bg_fill = rgb(0x252525);
            v.widgets.inactive.weak_bg_fill = rgb(0x121212);
            v.override_text_color = Some(rgb(0xf5f5f5));
        }
        self.theme.apply(&mut v);
        ctx.data_mut(|d| d.insert_temp(Id::new("palette"), self.theme));
        for w in [
            &mut v.widgets.inactive,
            &mut v.widgets.hovered,
            &mut v.widgets.active,
            &mut v.widgets.open,
        ] {
            w.corner_radius = self.round.into();
        }
        v.window_corner_radius = 14.into();
        v.selection.bg_fill = accent;
        v.selection.stroke = Stroke::new(1_f32, Color32::WHITE);
        ctx.set_visuals(v);
        ctx.layer_painter(LayerId::background()).rect_filled(
            ctx.screen_rect(),
            0,
            self.theme.bar(),
        );
        ctx.style_mut(|s| {
            s.spacing.item_spacing = vec2(9., if self.compact { 4. } else { 8. });
            s.spacing.button_padding = vec2(12., 7.);
            s.spacing.interact_size.y = 30.;
        });
    }
}
