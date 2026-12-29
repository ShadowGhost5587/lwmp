use std::sync::Arc;

use egui::{
    Color32, CornerRadius, FontData, FontDefinitions, FontFamily, Mesh, Pos2, Rect, Response,
    Sense, Shadow, Shape, Stroke, Ui, Visuals, pos2, vec2,
};

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub bg_canvas: Color32,
    pub bg_welcome: Color32,
    pub osc_glass_solid: Color32,
    pub sidebar_solid: Color32,
    pub surface_elevated: Color32,
    pub control_fill: Color32,
    pub control_hover: Color32,
    pub border_subtle: Color32,
    pub border_strong: Color32,
    pub border_rim_top: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_muted: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    pub accent_glow: Color32,
    pub warning: Color32,
}

impl Palette {
    pub fn iina_dark(low_effects: bool) -> Self {
        let osc_alpha = if low_effects { 246 } else { 196 };
        let sidebar_alpha = if low_effects { 250 } else { 216 };
        Self {
            bg_canvas: Color32::BLACK,
            bg_welcome: Color32::from_rgb(22, 23, 27),
            osc_glass_solid: Color32::from_rgba_unmultiplied(28, 29, 34, osc_alpha),
            sidebar_solid: Color32::from_rgba_unmultiplied(26, 27, 32, sidebar_alpha),
            surface_elevated: Color32::from_rgba_unmultiplied(38, 40, 48, 238),
            control_fill: Color32::from_rgba_unmultiplied(255, 255, 255, 16),
            control_hover: Color32::from_rgba_unmultiplied(255, 255, 255, 30),
            border_subtle: Color32::from_rgba_unmultiplied(255, 255, 255, 24),
            border_strong: Color32::from_rgba_unmultiplied(255, 255, 255, 44),
            border_rim_top: Color32::from_rgba_unmultiplied(255, 255, 255, 68),
            text_primary: Color32::from_rgb(245, 246, 250),
            text_secondary: Color32::from_rgb(176, 180, 190),
            text_muted: Color32::from_rgb(118, 122, 134),
            accent: Color32::from_rgb(10, 132, 255),
            accent_soft: Color32::from_rgba_unmultiplied(10, 132, 255, 52),
            accent_glow: Color32::from_rgba_unmultiplied(10, 132, 255, 86),
            warning: Color32::from_rgb(255, 159, 10),
        }
    }

    pub fn hud_shadow(low_effects: bool, alpha_mul: f32) -> Shadow {
        if low_effects || alpha_mul <= 0.01 {
            Shadow::NONE
        } else {
            Shadow {
                offset: [0, 10],
                blur: 28,
                spread: 0,
                color: Color32::from_rgba_unmultiplied(0, 0, 0, (140.0 * alpha_mul) as u8),
            }
        }
    }
}

pub fn configure_egui_style(ctx: &egui::Context) {
    configure_fonts(ctx);

    let p = Palette::iina_dark(false);
    let mut visuals = Visuals::dark();
    visuals.panel_fill = p.sidebar_solid;
    visuals.window_fill = p.surface_elevated;
    visuals.faint_bg_color = Color32::from_rgba_unmultiplied(255, 255, 255, 10);
    visuals.extreme_bg_color = p.bg_canvas;
    visuals.selection.bg_fill = p.accent_soft;
    visuals.selection.stroke = Stroke::new(1.0, p.accent);
    visuals.widgets.noninteractive.bg_fill = Color32::TRANSPARENT;
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, p.text_secondary);
    visuals.widgets.inactive.bg_fill = p.control_fill;
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, p.text_primary);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(8);
    visuals.widgets.hovered.bg_fill = p.control_hover;
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, p.text_primary);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(8);
    visuals.widgets.active.bg_fill = p.accent_soft;
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, p.text_primary);
    visuals.widgets.active.corner_radius = CornerRadius::same(8);
    visuals.window_corner_radius = CornerRadius::same(14);
    visuals.window_stroke = Stroke::new(1.0, p.border_subtle);
    visuals.slider_trailing_fill = true;
    ctx.set_theme(egui::Theme::Dark);
    ctx.set_visuals_of(egui::Theme::Dark, visuals);

    let mut style = (*ctx.style_of(egui::Theme::Dark)).clone();
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(10.0, 5.0);
    style.spacing.slider_width = 148.0;
    style.interaction.tooltip_delay = 0.2;
    ctx.set_style_of(egui::Theme::Dark, style);
}

fn configure_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    let prop_candidates = [
        "/usr/share/fonts/inter/InterVariable.ttf",
        "/usr/share/fonts/inter/Inter-Regular.ttf",
        "/usr/share/fonts/TTF/Inter-Regular.ttf",
        "/usr/share/fonts/noto/NotoSans-Regular.ttf",
    ];
    if let Some(bytes) = load_first_font(&prop_candidates) {
        fonts.font_data.insert(
            "lwmp_ui_sans".to_owned(),
            Arc::new(FontData::from_owned(bytes)),
        );
        if let Some(list) = fonts.families.get_mut(&FontFamily::Proportional) {
            list.insert(0, "lwmp_ui_sans".to_owned());
        }
    }

    let mono_candidates = [
        "/usr/share/fonts/TTF/FiraCode-Regular.ttf",
        "/usr/share/fonts/TTF/JetBrainsMono-Regular.ttf",
        "/usr/share/fonts/noto/NotoSansMono-Regular.ttf",
    ];
    if let Some(bytes) = load_first_font(&mono_candidates) {
        fonts.font_data.insert(
            "lwmp_ui_mono".to_owned(),
            Arc::new(FontData::from_owned(bytes)),
        );
        if let Some(list) = fonts.families.get_mut(&FontFamily::Monospace) {
            list.insert(0, "lwmp_ui_mono".to_owned());
        }
    }

    ctx.set_fonts(fonts);
}

fn load_first_font(paths: &[&str]) -> Option<Vec<u8>> {
    for path in paths {
        if let Ok(bytes) = std::fs::read(path) {
            return Some(bytes);
        }
    }
    None
}

pub fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

pub fn with_alpha(c: Color32, alpha_mul: f32) -> Color32 {
    let a = (c.a() as f32 * alpha_mul.clamp(0.0, 1.0)).round() as u8;
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| -> u8 { (x as f32 + (y as f32 - x as f32) * t).round() as u8 };
    Color32::from_rgba_unmultiplied(
        mix(a.r(), b.r()),
        mix(a.g(), b.g()),
        mix(a.b(), b.b()),
        mix(a.a(), b.a()),
    )
}

pub fn paint_vertical_gradient(
    painter: &egui::Painter,
    rect: Rect,
    top_col: Color32,
    bottom_col: Color32,
) {
    if rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    let mut mesh = Mesh::default();
    let idx = mesh.vertices.len() as u32;
    mesh.colored_vertex(rect.left_top(), top_col);
    mesh.colored_vertex(rect.right_top(), top_col);
    mesh.colored_vertex(rect.right_bottom(), bottom_col);
    mesh.colored_vertex(rect.left_bottom(), bottom_col);
    mesh.add_triangle(idx, idx + 1, idx + 2);
    mesh.add_triangle(idx, idx + 2, idx + 3);
    painter.add(Shape::mesh(mesh));
}

pub fn paint_glass_chrome(
    painter: &egui::Painter,
    rect: Rect,
    radius: f32,
    pal: Palette,
    alpha_mul: f32,
) {
    let r = CornerRadius::same(radius.round() as u8);
    painter.rect_stroke(
        rect,
        r,
        Stroke::new(1.0, with_alpha(pal.border_strong, alpha_mul * 0.72)),
        egui::StrokeKind::Inside,
    );
    // Subtle liquid glass specular top & bottom rim
    let inset_x = radius.max(10.0);
    if rect.width() > inset_x * 2.5 {
        let top_y = rect.top() + 1.0;
        painter.line_segment(
            [
                pos2(rect.left() + inset_x, top_y),
                pos2(rect.right() - inset_x, top_y),
            ],
            Stroke::new(1.0, with_alpha(pal.border_rim_top, alpha_mul * 0.85)),
        );
    }
}

pub fn toggle_switch(ui: &mut Ui, id_source: &str, value: &mut bool, pal: Palette) -> Response {
    let size = vec2(36.0, 20.0);
    let (rect, mut resp) = ui.allocate_exact_size(size, Sense::click());
    if resp.clicked() {
        *value = !*value;
        resp.mark_changed();
    }
    if ui.is_rect_visible(rect) {
        let anim =
            ui.ctx()
                .animate_bool_with_time(egui::Id::unique(("switch", id_source)), *value, 0.16);
        let hover_t = ui.ctx().animate_bool_with_time(
            egui::Id::unique(("switch_hover", id_source)),
            resp.hovered(),
            0.12,
        );
        let track_off =
            Color32::from_rgba_unmultiplied(255, 255, 255, (36.0 + 20.0 * hover_t) as u8);
        let track_col = lerp_color(track_off, pal.accent, anim);
        ui.painter().rect_filled(rect, 10.0, track_col);
        ui.painter().rect_stroke(
            rect,
            10.0,
            Stroke::new(
                1.0,
                Color32::from_rgba_unmultiplied(255, 255, 255, (28.0 + 52.0 * hover_t) as u8),
            ),
            egui::StrokeKind::Inside,
        );

        let thumb_x = egui::lerp((rect.left() + 10.0)..=(rect.right() - 10.0), anim);
        let thumb_r = egui::lerp(7.2..=8.1, hover_t);
        if hover_t > 0.02 {
            ui.painter().circle_filled(
                pos2(thumb_x, rect.center().y),
                thumb_r + 2.5 * hover_t,
                with_alpha(pal.accent_glow, 0.25 * hover_t),
            );
        }
        ui.painter()
            .circle_filled(pos2(thumb_x, rect.center().y), thumb_r, Color32::WHITE);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Interactive liquid-glass pill button with smooth animated hover highlight.
pub fn glass_pill_button(
    ui: &mut Ui,
    id_source: impl std::hash::Hash + std::fmt::Debug,
    label: &str,
    active: bool,
    pal: Palette,
    height: f32,
    font_size: f32,
) -> Response {
    let galley = ui.painter().layout_no_wrap(
        label.to_string(),
        egui::FontId::proportional(font_size),
        pal.text_primary,
    );
    let width = (galley.size().x + 16.0).max(height + 10.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    if ui.is_rect_visible(rect) {
        let hover_t = ui.ctx().animate_bool_with_time(
            ui.scope_id().with(("glass_pill", id_source)),
            resp.hovered(),
            0.13,
        );
        let pressed = resp.is_pointer_button_down_on();
        let base_fill = if active {
            with_alpha(pal.accent_soft, 0.95)
        } else {
            Color32::from_rgba_unmultiplied(255, 255, 255, 18)
        };
        let hover_fill = if active {
            Color32::from_rgba_unmultiplied(pal.accent.r(), pal.accent.g(), pal.accent.b(), 88)
        } else {
            Color32::from_rgba_unmultiplied(255, 255, 255, 42)
        };
        let fill = if pressed {
            Color32::from_rgba_unmultiplied(255, 255, 255, 58)
        } else {
            lerp_color(base_fill, hover_fill, hover_t)
        };
        let corner = (height * 0.5).round() as u8;
        ui.painter()
            .rect_filled(rect, CornerRadius::same(corner), fill);
        let stroke_col = if active {
            lerp_color(with_alpha(pal.accent, 0.72), Color32::WHITE, hover_t * 0.28)
        } else {
            lerp_color(pal.border_subtle, pal.border_strong, hover_t)
        };
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(corner),
            Stroke::new(1.0, stroke_col),
            egui::StrokeKind::Inside,
        );
        let text_col = if active {
            lerp_color(pal.accent, Color32::WHITE, 0.35 + 0.45 * hover_t)
        } else {
            lerp_color(pal.text_secondary, Color32::WHITE, hover_t)
        };
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            label,
            egui::FontId::proportional(font_size),
            text_col,
        );
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn modern_slider(
    ui: &mut Ui,
    id_source: &str,
    value: &mut f64,
    min: f64,
    max: f64,
    pal: Palette,
) -> bool {
    let width = ui.available_width().max(80.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 20.0), Sense::click_and_drag());
    let mut changed = false;

    if (resp.dragged() || resp.clicked())
        && let Some(pos) = resp.interact_pointer_pos()
    {
        let t = ((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0) as f64;
        let next = min + (max - min) * t;
        if (next - *value).abs() > f64::EPSILON {
            *value = next;
            changed = true;
        }
    }

    if ui.is_rect_visible(rect) {
        let ratio = if max > min {
            ((*value - min) / (max - min)).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        let active = resp.hovered() || resp.dragged();
        let hover_anim = ui.ctx().animate_bool_with_time(
            egui::Id::unique(("slider_hover", id_source)),
            active,
            0.14,
        );

        let track_h = egui::lerp(3.5..=5.0, hover_anim);
        let track_rect = Rect::from_center_size(rect.center(), vec2(rect.width(), track_h));
        ui.painter().rect_filled(
            track_rect,
            track_h * 0.5,
            Color32::from_rgba_unmultiplied(255, 255, 255, 34),
        );

        let fill_w = track_rect.width() * ratio;
        if fill_w > 0.0 {
            ui.painter().rect_filled(
                Rect::from_min_size(track_rect.min, vec2(fill_w, track_h)),
                track_h * 0.5,
                pal.accent,
            );
        }

        let knob_x =
            (track_rect.left() + fill_w).clamp(track_rect.left() + 6.0, track_rect.right() - 6.0);
        let knob_r = egui::lerp(5.5..=7.5, hover_anim);
        if hover_anim > 0.05 {
            ui.painter().circle_filled(
                pos2(knob_x, track_rect.center().y),
                knob_r + 3.0 * hover_anim,
                with_alpha(pal.accent_glow, hover_anim * 0.65),
            );
        }
        ui.painter()
            .circle_filled(pos2(knob_x, track_rect.center().y), knob_r, Color32::WHITE);
    }

    changed
}

pub fn paint_glow_disc(painter: &egui::Painter, center: Pos2, radius: f32, color: Color32) {
    for i in 0..4 {
        let t = i as f32 / 4.0;
        let r = radius * (0.45 + 0.55 * (1.0 - t));
        let alpha = (color.a() as f32 * (0.22 * (t + 0.3))).round() as u8;
        painter.circle_filled(
            center,
            r,
            Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha),
        );
    }
}

pub fn paint_liquid_welcome_bg(painter: &egui::Painter, rect: Rect) {
    paint_vertical_gradient(
        painter,
        rect,
        Color32::from_rgb(17, 20, 29),
        Color32::from_rgb(10, 12, 18),
    );
    paint_glow_disc(
        painter,
        pos2(
            rect.left() + rect.width() * 0.24,
            rect.top() + rect.height() * 0.42,
        ),
        rect.width().max(rect.height()) * 0.46,
        Color32::from_rgba_unmultiplied(10, 132, 255, 86),
    );
    paint_glow_disc(
        painter,
        pos2(
            rect.right() - rect.width() * 0.16,
            rect.bottom() - rect.height() * 0.22,
        ),
        rect.width().max(rect.height()) * 0.38,
        Color32::from_rgba_unmultiplied(94, 92, 230, 62),
    );
}
