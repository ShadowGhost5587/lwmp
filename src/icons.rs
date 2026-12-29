use std::collections::HashMap;

use egui::{
    Color32, ColorImage, CornerRadius, Pos2, Rect, Response, Sense, Stroke, TextureHandle,
    TextureOptions, Ui, pos2, vec2,
};

use crate::theme::{lerp_color, paint_glow_disc, with_alpha};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IconKind {
    Play,
    Pause,
    Prev,
    Next,
    SeekBack,
    SeekForward,
    Volume,
    Muted,
    Playlist,
    QuickSettings,
    Pin,
    Fullscreen,
    ExitFullscreen,
    FolderOpen,
    Info,
    Keyboard,
    Close,
    Trash,
    ChevronLeft,
    Pip,
    Subtitles,
    RotateCcw,
    RotateCw,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrafficLightKind {
    Close,
    Minimize,
    Zoom,
}

pub struct IconSet {
    textures: HashMap<IconKind, TextureHandle>,
}

impl IconSet {
    pub fn new(ctx: &egui::Context) -> Self {
        let mut textures = HashMap::new();
        for kind in [
            IconKind::Play,
            IconKind::Pause,
            IconKind::Prev,
            IconKind::Next,
            IconKind::SeekBack,
            IconKind::SeekForward,
            IconKind::Volume,
            IconKind::Muted,
            IconKind::Playlist,
            IconKind::QuickSettings,
            IconKind::Pin,
            IconKind::Fullscreen,
            IconKind::ExitFullscreen,
            IconKind::FolderOpen,
            IconKind::Info,
            IconKind::Keyboard,
            IconKind::Close,
            IconKind::Trash,
            IconKind::ChevronLeft,
            IconKind::Pip,
            IconKind::Subtitles,
            IconKind::RotateCcw,
            IconKind::RotateCw,
        ] {
            if let Some(img) = rasterize_svg(svg_markup(kind), 64) {
                let handle =
                    ctx.load_texture(format!("icon_{kind:?}"), img, TextureOptions::LINEAR);
                textures.insert(kind, handle);
            }
        }
        Self { textures }
    }

    pub fn paint(&self, painter: &egui::Painter, rect: Rect, kind: IconKind, tint: Color32) {
        if let Some(tex) = self.textures.get(&kind) {
            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            painter.image(tex.id(), rect, uv, tint);
        }
    }
}

fn rasterize_svg(svg: &str, size_px: u32) -> Option<ColorImage> {
    let opt = resvg::usvg::Options::default();
    let resolvers = resvg::usvg::Resolvers::default();
    let tree = resvg::usvg::Tree::from_str(svg, &opt, &resolvers).ok()?;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(size_px, size_px)?;
    let svg_size = tree.size();
    let sx = size_px as f32 / svg_size.width().max(1.0);
    let sy = size_px as f32 / svg_size.height().max(1.0);
    let transform = resvg::tiny_skia::Transform::from_scale(sx, sy);
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    Some(ColorImage::from_rgba_premultiplied(
        [size_px as usize, size_px as usize],
        pixmap.data(),
    ))
}

fn svg_markup(kind: IconKind) -> &'static str {
    match kind {
        IconKind::Play => {
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="#ffffff"><path d="M8.1 5.1c-1.15-.7-2.6.13-2.6 1.48v10.84c0 1.35 1.45 2.18 2.6 1.48l9.1-5.42c1.13-.67 1.13-2.29 0-2.96L8.1 5.1z"/></svg>"##
        }
        IconKind::Pause => {
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="#ffffff"><rect x="5.8" y="4.8" width="4.4" height="14.4" rx="2.1"/><rect x="13.8" y="4.8" width="4.4" height="14.4" rx="2.1"/></svg>"##
        }
        IconKind::Prev => {
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="#ffffff"><rect x="4.5" y="5.5" width="2.5" height="13" rx="1.25"/><path d="M18.6 6.4c0-1.05-1.16-1.69-2.04-1.12l-7.8 5.1a1.34 1.34 0 0 0 0 2.24l7.8 5.1c.88.57 2.04-.07 2.04-1.12V6.4z"/></svg>"##
        }
        IconKind::Next => {
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="#ffffff"><rect x="17" y="5.5" width="2.5" height="13" rx="1.25"/><path d="M5.4 6.4c0-1.05 1.16-1.69 2.04-1.12l7.8 5.1a1.34 1.34 0 0 1 0 2.24l-7.8 5.1C6.56 18.3 5.4 17.65 5.4 16.6V6.4z"/></svg>"##
        }
        IconKind::SeekBack => {
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M4.2 11.2a8.2 8.2 0 1 0 2.15-4.95L4 8.4"/><path d="M4 4.2v4.3h4.3"/><path d="M9.3 10.1v4.7" stroke-width="1.75"/><path d="M8.3 11.1l1-1" stroke-width="1.75"/><rect x="11.8" y="10.1" width="3.8" height="4.7" rx="1.9" stroke-width="1.75"/></svg>"##
        }
        IconKind::SeekForward => {
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M19.8 11.2a8.2 8.2 0 1 1-2.15-4.95L20 8.4"/><path d="M20 4.2v4.3h-4.3"/><path d="M9.1 10.1v4.7" stroke-width="1.75"/><path d="M8.1 11.1l1-1" stroke-width="1.75"/><rect x="11.6" y="10.1" width="3.8" height="4.7" rx="1.9" stroke-width="1.75"/></svg>"##
        }
        IconKind::Volume => {
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M11 5.5 6.8 9H3.5A1.5 1.5 0 0 0 2 10.5v3A1.5 1.5 0 0 0 3.5 15h3.3L11 18.5a.8.8 0 0 0 1.3-.62V6.12a.8.8 0 0 0-1.3-.62z" fill="#ffffff" stroke="none"/><path d="M15.8 8.8a4.6 4.6 0 0 1 0 6.4"/><path d="M18.8 6a8.6 8.6 0 0 1 0 12"/></svg>"##
        }
        IconKind::Muted => {
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M11 5.5 6.8 9H3.5A1.5 1.5 0 0 0 2 10.5v3A1.5 1.5 0 0 0 3.5 15h3.3L11 18.5a.8.8 0 0 0 1.3-.62V6.12a.8.8 0 0 0-1.3-.62z" fill="#ffffff" stroke="none"/><path d="m21 9.5-5 5"/><path d="m16 9.5 5 5"/></svg>"##
        }
        IconKind::Playlist => {
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 6.5h8.5"/><path d="M12 12h8.5"/><path d="M4.5 17.5h16"/><path d="M4.5 4.8c0-.6.65-.97 1.17-.67l4.1 2.38c.52.3.52 1.04 0 1.34l-4.1 2.38c-.52.3-1.17-.07-1.17-.67V4.8z" fill="#ffffff" stroke="none"/></svg>"##
        }
        IconKind::QuickSettings => {
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3.5 6.5h17"/><path d="M3.5 12h17"/><path d="M3.5 17.5h17"/><circle cx="8.5" cy="6.5" r="2.3" fill="#ffffff"/><circle cx="15.5" cy="12" r="2.3" fill="#ffffff"/><circle cx="9.5" cy="17.5" r="2.3" fill="#ffffff"/></svg>"##
        }
        IconKind::Pin => {
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 17v5"/><path d="M9 10.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H8a2 2 0 0 0 0 4 1 1 0 0 1 1 1z"/></svg>"##
        }
        IconKind::Fullscreen => {
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M15 3.5h5.5V9"/><path d="M9 20.5H3.5V15"/><path d="M20.5 3.5 14 10"/><path d="M3.5 20.5 10 14"/></svg>"##
        }
        IconKind::ExitFullscreen => {
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4.5 14H10v5.5"/><path d="M19.5 10H14V4.5"/><path d="M14 10 20.5 3.5"/><path d="M3.5 20.5 10 14"/></svg>"##
        }
        IconKind::FolderOpen => {
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M3.5 18.5a2 2 0 0 0 2 2h13a2 2 0 0 0 2-2V9a2 2 0 0 0-2-2h-6.8a1.8 1.8 0 0 1-1.5-.8l-.7-1a1.8 1.8 0 0 0-1.5-.8H5.5a2 2 0 0 0-2 2v12.1z"/></svg>"##
        }
        IconKind::Info => {
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9.2"/><path d="M12 16v-4.5"/><circle cx="12" cy="8.1" r="0.95" fill="#ffffff" stroke="none"/></svg>"##
        }
        IconKind::Keyboard => {
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><rect width="20" height="14" x="2" y="5" rx="3"/><circle cx="6.5" cy="9.5" r="0.8" fill="#ffffff" stroke="none"/><circle cx="10.2" cy="9.5" r="0.8" fill="#ffffff" stroke="none"/><circle cx="13.8" cy="9.5" r="0.8" fill="#ffffff" stroke="none"/><circle cx="17.5" cy="9.5" r="0.8" fill="#ffffff" stroke="none"/><path d="M7.5 14.5h9"/></svg>"##
        }
        IconKind::Close => {
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="2.2" stroke-linecap="round"><path d="M17.5 6.5 6.5 17.5"/><path d="m6.5 6.5 11 11"/></svg>"##
        }
        IconKind::Trash => {
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M4 6.5h16"/><path d="M18.5 6.5v12a2 2 0 0 1-2 2h-9a2 2 0 0 1-2-2v-12"/><path d="M9 6.5V4.8A1.8 1.8 0 0 1 10.8 3h2.4A1.8 1.8 0 0 1 15 4.8v1.7"/></svg>"##
        }
        IconKind::ChevronLeft => {
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"><path d="m14.5 18-6-6 6-6"/></svg>"##
        }
        IconKind::Pip => {
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><rect width="19" height="14.5" x="2.5" y="4.75" rx="3"/><rect width="7.5" height="5.2" x="11.5" y="11.5" rx="1.4" fill="#ffffff" stroke="none"/></svg>"##
        }
        IconKind::Subtitles => {
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><rect width="19" height="14.5" x="2.5" y="4.75" rx="3.2"/><path d="M6.8 12.5h4.2"/><path d="M13.5 12.5h3.7"/><path d="M6.8 15.6h6.4"/><path d="M15.4 15.6h1.8"/></svg>"##
        }
        IconKind::RotateCcw => {
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3.5 12a8.5 8.5 0 1 0 2.75-6.25L3.5 8.2"/><path d="M3.5 3.5v4.7h4.7"/></svg>"##
        }
        IconKind::RotateCw => {
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M20.5 12a8.5 8.5 0 1 1-2.75-6.25L20.5 8.2"/><path d="M20.5 3.5v4.7h-4.7"/></svg>"##
        }
    }
}

pub fn traffic_light_group(ui: &mut Ui, is_fullscreen: bool, alpha_mul: f32) -> (bool, bool, bool) {
    let mut close_clicked = false;
    let mut min_clicked = false;
    let mut zoom_clicked = false;

    let (group_rect, _) = ui.allocate_exact_size(vec2(54.0, 18.0), Sense::hover());
    let pointer_in_group = ui
        .ctx()
        .pointer_hover_pos()
        .is_some_and(|p| group_rect.expand(4.0).contains(p));
    let glyph_anim = ui.ctx().animate_bool_with_time(
        ui.scope_id().with("traffic_glyphs"),
        pointer_in_group,
        0.12,
    );

    let items = [
        (
            TrafficLightKind::Close,
            Color32::from_rgb(255, 95, 87),
            Color32::from_rgb(138, 20, 15),
            "Close Window (Ctrl+Q)",
        ),
        (
            TrafficLightKind::Minimize,
            Color32::from_rgb(254, 188, 46),
            Color32::from_rgb(140, 86, 8),
            "Minimize",
        ),
        (
            TrafficLightKind::Zoom,
            Color32::from_rgb(40, 200, 64),
            Color32::from_rgb(12, 98, 24),
            if is_fullscreen {
                "Exit Fullscreen (F)"
            } else {
                "Enter Fullscreen (F)"
            },
        ),
    ];

    for (idx, (kind, fill, glyph_col, tooltip)) in items.into_iter().enumerate() {
        let center = pos2(
            group_rect.left() + 7.0 + idx as f32 * 20.0,
            group_rect.center().y,
        );
        let btn_rect = Rect::from_center_size(center, vec2(14.0, 14.0));
        let resp = ui.interact(
            btn_rect,
            ui.scope_id().with(("traffic_light", idx)),
            Sense::click(),
        );
        let painter = ui.painter();
        let radius = 6.0;
        let base_fill = if resp.is_pointer_button_down_on() {
            fill.linear_multiply(0.8)
        } else {
            fill
        };
        painter.circle_filled(center, radius, with_alpha(base_fill, alpha_mul));
        painter.circle_stroke(
            center,
            radius,
            Stroke::new(
                0.6,
                Color32::from_rgba_unmultiplied(0, 0, 0, (70.0 * alpha_mul) as u8),
            ),
        );

        if glyph_anim > 0.04 {
            let g_col = with_alpha(glyph_col, alpha_mul * glyph_anim);
            let stroke = Stroke::new(1.3, g_col);
            match kind {
                TrafficLightKind::Close => {
                    let d = 2.6;
                    painter.line_segment(
                        [
                            pos2(center.x - d, center.y - d),
                            pos2(center.x + d, center.y + d),
                        ],
                        stroke,
                    );
                    painter.line_segment(
                        [
                            pos2(center.x + d, center.y - d),
                            pos2(center.x - d, center.y + d),
                        ],
                        stroke,
                    );
                }
                TrafficLightKind::Minimize => {
                    painter.line_segment(
                        [
                            pos2(center.x - 3.2, center.y),
                            pos2(center.x + 3.2, center.y),
                        ],
                        stroke,
                    );
                }
                TrafficLightKind::Zoom => {
                    let pts1 = vec![
                        pos2(center.x - 3.0, center.y - 3.0),
                        pos2(center.x + 0.6, center.y - 3.0),
                        pos2(center.x - 3.0, center.y + 0.6),
                    ];
                    let pts2 = vec![
                        pos2(center.x + 3.0, center.y + 3.0),
                        pos2(center.x - 0.6, center.y + 3.0),
                        pos2(center.x + 3.0, center.y - 0.6),
                    ];
                    painter.add(egui::Shape::convex_polygon(pts1, g_col, Stroke::NONE));
                    painter.add(egui::Shape::convex_polygon(pts2, g_col, Stroke::NONE));
                }
            }
        }

        let clicked = resp.on_hover_text(tooltip).clicked();
        match kind {
            TrafficLightKind::Close => close_clicked = clicked,
            TrafficLightKind::Minimize => min_clicked = clicked,
            TrafficLightKind::Zoom => zoom_clicked = clicked,
        }
    }

    (close_clicked, min_clicked, zoom_clicked)
}

#[allow(clippy::too_many_arguments)]
pub fn icon_button(
    ui: &mut Ui,
    icons: &IconSet,
    kind: IconKind,
    size: f32,
    active: bool,
    accent: Color32,
    alpha_mul: f32,
    tooltip: &str,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    if ui.is_rect_visible(rect) {
        let hovered = response.hovered();
        let pressed = response.is_pointer_button_down_on();
        let hover_t = ui.ctx().animate_bool_with_time(
            ui.scope_id().with(("icon_btn_hover", kind, tooltip)),
            hovered,
            0.12,
        );

        let bg = if active {
            with_alpha(
                Color32::from_rgba_unmultiplied(
                    accent.r(),
                    accent.g(),
                    accent.b(),
                    (54.0 + 26.0 * hover_t) as u8,
                ),
                alpha_mul,
            )
        } else if pressed {
            Color32::from_rgba_unmultiplied(255, 255, 255, (48.0 * alpha_mul) as u8)
        } else if hover_t > 0.02 {
            Color32::from_rgba_unmultiplied(255, 255, 255, (34.0 * hover_t * alpha_mul) as u8)
        } else {
            Color32::TRANSPARENT
        };
        let corner = (size * 0.5).min(8.0);
        if bg != Color32::TRANSPARENT {
            ui.painter().rect_filled(rect, corner, bg);
        }
        if hover_t > 0.02 || active {
            let stroke_col = if active {
                with_alpha(accent, (0.45 + 0.35 * hover_t) * alpha_mul)
            } else {
                Color32::from_rgba_unmultiplied(255, 255, 255, (46.0 * hover_t * alpha_mul) as u8)
            };
            ui.painter().rect_stroke(
                rect,
                corner,
                Stroke::new(1.0, stroke_col),
                egui::StrokeKind::Inside,
            );
        }

        let base_col = if active {
            lerp_color(accent, Color32::WHITE, hover_t * 0.25)
        } else {
            lerp_color(Color32::from_rgb(214, 219, 230), Color32::WHITE, hover_t)
        };
        let icon_scale = 0.62 + 0.05 * hover_t;
        let icon_rect =
            Rect::from_center_size(rect.center(), vec2(size * icon_scale, size * icon_scale));
        icons.paint(
            ui.painter(),
            icon_rect,
            kind,
            with_alpha(base_col, alpha_mul),
        );
    }
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tooltip)
}

pub fn osc_play_button(
    ui: &mut Ui,
    icons: &IconSet,
    paused: bool,
    size: f32,
    alpha_mul: f32,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    if ui.is_rect_visible(rect) {
        let hovered = response.hovered();
        let pressed = response.is_pointer_button_down_on();
        let hover_t =
            ui.ctx()
                .animate_bool_with_time(ui.scope_id().with("osc_play_hover"), hovered, 0.12);
        if pressed || hover_t > 0.02 {
            let a = if pressed { 52.0 } else { 34.0 * hover_t };
            ui.painter().circle_filled(
                rect.center(),
                size * 0.48,
                Color32::from_rgba_unmultiplied(255, 255, 255, (a * alpha_mul) as u8),
            );
            ui.painter().circle_stroke(
                rect.center(),
                size * 0.48,
                Stroke::new(
                    1.0,
                    Color32::from_rgba_unmultiplied(
                        255,
                        255,
                        255,
                        (56.0 * hover_t * alpha_mul) as u8,
                    ),
                ),
            );
        }
        let icon = if paused {
            IconKind::Play
        } else {
            IconKind::Pause
        };
        let icon_scale = 0.68 + 0.06 * hover_t;
        let icon_rect =
            Rect::from_center_size(rect.center(), vec2(size * icon_scale, size * icon_scale));
        icons.paint(
            ui.painter(),
            icon_rect,
            icon,
            with_alpha(Color32::WHITE, alpha_mul),
        );
    }
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(if paused {
            "Play (Space)"
        } else {
            "Pause (Space)"
        })
}

pub fn draw_iina_emblem(
    painter: &egui::Painter,
    icons: &IconSet,
    center: Pos2,
    size: f32,
    accent: Color32,
) {
    paint_glow_disc(
        painter,
        center,
        size * 0.85,
        Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 150),
    );
    let outer = Rect::from_center_size(center, vec2(size, size));
    let rounding = CornerRadius::same((size * 0.24) as u8);
    painter.rect_filled(outer, rounding, Color32::from_rgb(32, 35, 46));
    painter.rect_stroke(
        outer,
        rounding,
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 48)),
        egui::StrokeKind::Inside,
    );

    painter.circle_filled(center, size * 0.34, accent);
    painter.circle_filled(
        center,
        size * 0.29,
        Color32::from_rgb(
            accent.r().saturating_add(24),
            accent.g().saturating_add(22),
            255,
        ),
    );
    let play_rect = Rect::from_center_size(
        center + vec2(size * 0.02, 0.0),
        vec2(size * 0.32, size * 0.32),
    );
    icons.paint(painter, play_rect, IconKind::Play, Color32::WHITE);
}
