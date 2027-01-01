//! Visual identity taken from KittenBot Studio and www.kittencode.net.
//!
//! The palette tokens mirror Studio's `theme.rs`: deep violet background with
//! three soft glows, translucent glass cards, pill navigation and the purple /
//! mint / orange accents. A light variant keeps the same geometry.

use std::sync::Arc;

use eframe::egui::{
    self, Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Frame, Id,
    Margin, Painter, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2,
};

#[derive(Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    pub background: Color32,
    pub surface: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub accent_bright: Color32,
    pub orange: Color32,
    pub mint: Color32,
    pub border: Color32,
    pub border_bright: Color32,
    pub canvas: Color32,
    pub card_hover: Color32,
    pub selection: Color32,
    pub dim: Color32,
    pub hover: Color32,
    pub primary_a: Color32,
    pub primary_b: Color32,
    pub primary_c: Color32,
    pub primary_edge: Color32,
    pub primary_text: Color32,
    pub glass_top: Color32,
    pub glass_bottom: Color32,
    pub error: Color32,
    backdrop_from: [f32; 3],
    backdrop_to: [f32; 3],
    glows: [(f32, f32, [f32; 3], f32, f32); 3],
}

fn accent_pair(accent: &str, dark: bool) -> (Color32, Color32) {
    if dark {
        match accent {
            "blue" => (
                Color32::from_rgb(0x4f, 0x8f, 0xf7),
                Color32::from_rgb(0xa9, 0xc9, 0xff),
            ),
            "green" => (
                Color32::from_rgb(0x37, 0xb9, 0x8a),
                Color32::from_rgb(0x9a, 0xf0, 0xcf),
            ),
            "orange" => (
                Color32::from_rgb(0xf5, 0x9e, 0x4a),
                Color32::from_rgb(0xff, 0xc7, 0x8f),
            ),
            "red" => (
                Color32::from_rgb(0xe5, 0x64, 0x6e),
                Color32::from_rgb(0xff, 0xb3, 0xb8),
            ),
            "rose" => (
                Color32::from_rgb(0xe8, 0x6a, 0x9c),
                Color32::from_rgb(0xff, 0xb3, 0xd1),
            ),
            "cyan" => (
                Color32::from_rgb(0x3c, 0xbf, 0xd4),
                Color32::from_rgb(0x9d, 0xec, 0xf7),
            ),
            "amber" => (
                Color32::from_rgb(0xe8, 0xa8, 0x3a),
                Color32::from_rgb(0xff, 0xd3, 0x8a),
            ),
            "indigo" => (
                Color32::from_rgb(0x6f, 0x7c, 0xf5),
                Color32::from_rgb(0xb3, 0xbc, 0xff),
            ),
            _ => (
                Color32::from_rgb(0x91, 0x64, 0xed),
                Color32::from_rgb(0xc6, 0xb0, 0xff),
            ),
        }
    } else {
        match accent {
            "blue" => (
                Color32::from_rgb(0x2f, 0x6f, 0xd6),
                Color32::from_rgb(0x1f, 0x55, 0xae),
            ),
            "green" => (
                Color32::from_rgb(0x1c, 0x8f, 0x69),
                Color32::from_rgb(0x12, 0x6f, 0x50),
            ),
            "orange" => (
                Color32::from_rgb(0xc9, 0x6f, 0x1e),
                Color32::from_rgb(0xa5, 0x57, 0x12),
            ),
            "red" => (
                Color32::from_rgb(0xc0, 0x3e, 0x4c),
                Color32::from_rgb(0x9c, 0x2c, 0x39),
            ),
            "rose" => (
                Color32::from_rgb(0xc2, 0x3f, 0x74),
                Color32::from_rgb(0x9c, 0x2b, 0x5b),
            ),
            "cyan" => (
                Color32::from_rgb(0x1c, 0x86, 0x9c),
                Color32::from_rgb(0x12, 0x68, 0x7a),
            ),
            "amber" => (
                Color32::from_rgb(0xb0, 0x76, 0x15),
                Color32::from_rgb(0x8a, 0x5a, 0x0d),
            ),
            "indigo" => (
                Color32::from_rgb(0x4d, 0x5b, 0xd6),
                Color32::from_rgb(0x3a, 0x46, 0xb0),
            ),
            _ => (
                Color32::from_rgb(0x7b, 0x4f, 0xd6),
                Color32::from_rgb(0x60, 0x37, 0xb5),
            ),
        }
    }
}

pub fn palette(dark: bool, accent: &str) -> Palette {
    let (accent, accent_bright) = accent_pair(accent, dark);
    if dark {
        Palette {
            dark,
            background: Color32::from_rgb(0x0b, 0x0c, 0x1a),
            surface: Color32::from_rgb(0x19, 0x19, 0x2b),
            text: Color32::from_rgb(0xfb, 0xfa, 0xff),
            muted: Color32::from_rgb(0xc1, 0xc3, 0xd6),
            accent,
            accent_bright,
            orange: Color32::from_rgb(0xff, 0xb5, 0x67),
            mint: Color32::from_rgb(0xa4, 0xff, 0xdc),
            border: Color32::from_rgb(0x2f, 0x2f, 0x41),
            border_bright: Color32::from_rgb(0x4c, 0x4c, 0x5a),
            canvas: Color32::from_rgb(0x0f, 0x10, 0x23),
            card_hover: Color32::from_rgb(0x32, 0x30, 0x44),
            selection: Color32::from_rgb(0x33, 0x2d, 0x4c),
            dim: Color32::from_rgba_premultiplied(114, 115, 126, 150),
            hover: Color32::from_rgba_premultiplied(28, 26, 30, 30),
            primary_a: Color32::from_rgb(0xef, 0xe5, 0xff),
            primary_b: Color32::from_rgb(0xc0, 0xa7, 0xf2),
            primary_c: Color32::from_rgb(0xa5, 0xe3, 0xd8),
            primary_edge: Color32::from_rgb(0xe6, 0xd9, 0xfc),
            primary_text: Color32::from_rgb(0x20, 0x17, 0x33),
            glass_top: Color32::from_rgba_premultiplied(60, 59, 61, 61),
            glass_bottom: Color32::from_rgba_premultiplied(15, 21, 20, 23),
            error: Color32::from_rgb(0xff, 0xb5, 0x67),
            backdrop_from: [0x16 as f32, 0x11 as f32, 0x29 as f32],
            backdrop_to: [0x10 as f32, 0x1c as f32, 0x27 as f32],
            glows: [
                (0.87, 0.14, [78.0, 196.0, 177.0], 0.20, 0.35),
                (0.14, 0.00, [138.0, 82.0, 226.0], 0.31, 0.49),
                (0.11, 0.61, [107.0, 66.0, 192.0], 0.19, 0.58),
            ],
        }
    } else {
        Palette {
            dark,
            background: Color32::from_rgb(0xf6, 0xf4, 0xfb),
            surface: Color32::from_rgb(0xff, 0xff, 0xff),
            text: Color32::from_rgb(0x1c, 0x18, 0x30),
            muted: Color32::from_rgb(0x5a, 0x58, 0x70),
            accent,
            accent_bright,
            orange: Color32::from_rgb(0xb8, 0x6a, 0x1e),
            mint: Color32::from_rgb(0x0e, 0x8f, 0x75),
            border: Color32::from_rgb(0xd9, 0xd5, 0xea),
            border_bright: Color32::from_rgb(0xb8, 0xb2, 0xd4),
            canvas: Color32::from_rgb(0xef, 0xed, 0xf7),
            card_hover: Color32::from_rgb(0xf1, 0xee, 0xfb),
            selection: Color32::from_rgb(0xe7, 0xde, 0xfb),
            dim: Color32::from_rgb(0x8a, 0x87, 0x9e),
            hover: Color32::from_rgba_premultiplied(18, 14, 26, 18),
            primary_a: Color32::from_rgb(0x7b, 0x4f, 0xd6),
            primary_b: Color32::from_rgb(0x6a, 0x3f, 0xc4),
            primary_c: Color32::from_rgb(0x2a, 0x9c, 0x8f),
            primary_edge: Color32::from_rgb(0x9a, 0x7f, 0xe0),
            primary_text: Color32::from_rgb(0xff, 0xff, 0xff),
            glass_top: Color32::from_rgba_premultiplied(52, 50, 62, 40),
            glass_bottom: Color32::from_rgba_premultiplied(10, 28, 24, 18),
            error: Color32::from_rgb(0xc9, 0x6f, 0x1e),
            backdrop_from: [0xec as f32, 0xe6 as f32, 0xfb as f32],
            backdrop_to: [0xe4 as f32, 0xf1 as f32, 0xef as f32],
            glows: [
                (0.87, 0.14, [120.0, 220.0, 200.0], 0.28, 0.35),
                (0.14, 0.00, [176.0, 140.0, 240.0], 0.30, 0.49),
                (0.11, 0.61, [165.0, 140.0, 226.0], 0.18, 0.58),
            ],
        }
    }
}

pub fn install(ctx: &Context, palette: &Palette) {
    ctx.data_mut(|data| data.insert_temp(Id::new("kitten-palette"), *palette));
    let mut visuals = if palette.dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    visuals.panel_fill = Color32::TRANSPARENT;
    visuals.window_fill = palette.surface;
    visuals.extreme_bg_color = palette.canvas;
    visuals.faint_bg_color = palette.surface;
    visuals.override_text_color = Some(palette.text);

    setup_widgets(&mut visuals, palette);
    visuals.selection.bg_fill = palette.selection;
    visuals.selection.stroke = Stroke::new(1.0_f32, palette.accent_bright);
    visuals.hyperlink_color = palette.accent_bright;
    visuals.warn_fg_color = palette.orange;
    visuals.error_fg_color = palette.error;
    visuals.code_bg_color = palette.canvas;
    visuals.text_cursor.stroke = Stroke::new(1.5_f32, palette.accent_bright);
    visuals.window_stroke = Stroke::new(1.0_f32, palette.border);
    visuals.window_corner_radius = CornerRadius::same(24);
    visuals.menu_corner_radius = CornerRadius::same(14);
    let shadow = egui::epaint::Shadow {
        offset: [0, 24],
        blur: 70,
        spread: 0,
        color: if palette.dark {
            Color32::from_rgba_premultiplied(1, 2, 5, 82)
        } else {
            Color32::from_rgba_premultiplied(40, 32, 70, 30)
        },
    };
    visuals.window_shadow = shadow;
    visuals.popup_shadow = shadow;
    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = Vec2::new(10.0, 8.0);
    style.spacing.button_padding = Vec2::new(14.0, 8.0);
    style.spacing.menu_margin = Margin::same(10);
    ctx.set_style(style);
}

fn setup_widgets(visuals: &mut egui::Visuals, palette: &Palette) {
    let radius = CornerRadius::same(12);
    visuals.widgets.noninteractive.bg_fill = palette.surface;
    visuals.widgets.noninteractive.weak_bg_fill = palette.surface;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, palette.border);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, palette.text);
    visuals.widgets.noninteractive.corner_radius = radius;

    visuals.widgets.inactive.bg_fill = palette.surface;
    visuals.widgets.inactive.weak_bg_fill = palette.surface;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, palette.border);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, palette.muted);
    visuals.widgets.inactive.corner_radius = radius;

    visuals.widgets.hovered.bg_fill = palette.card_hover;
    visuals.widgets.hovered.weak_bg_fill = palette.card_hover;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, palette.border_bright);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, palette.text);
    visuals.widgets.hovered.corner_radius = radius;

    visuals.widgets.active.bg_fill = palette.selection;
    visuals.widgets.active.weak_bg_fill = palette.selection;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, palette.accent);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, palette.text);
    visuals.widgets.active.corner_radius = radius;

    visuals.widgets.open.bg_fill = palette.card_hover;
    visuals.widgets.open.weak_bg_fill = palette.card_hover;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, palette.border_bright);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, palette.text);
    visuals.widgets.open.corner_radius = radius;
}

pub fn palette_of(ctx: &Context) -> Palette {
    ctx.data(|data| data.get_temp::<Palette>(Id::new("kitten-palette")))
        .unwrap_or_else(|| palette(true, "purple"))
}

/// Stable colour for a tag. Hierarchical tags (`parent/child`) share the
/// colour of their root label.
pub fn tag_color(tag: &str) -> Color32 {
    const COLORS: [Color32; 8] = [
        Color32::from_rgb(0x9a, 0x6c, 0xf0),
        Color32::from_rgb(0x4f, 0x8f, 0xf7),
        Color32::from_rgb(0x37, 0xb9, 0x8a),
        Color32::from_rgb(0xf5, 0x9e, 0x4a),
        Color32::from_rgb(0xe5, 0x64, 0x6e),
        Color32::from_rgb(0x3c, 0xbf, 0xd4),
        Color32::from_rgb(0xd8, 0x7c, 0xb8),
        Color32::from_rgb(0x8d, 0x9b, 0xf0),
    ];
    let root = tag.split('/').next().unwrap_or(tag).to_lowercase();
    let mut hash: u32 = 2166136261;
    for byte in root.bytes() {
        hash = (hash ^ u32::from(byte)).wrapping_mul(16777619);
    }
    COLORS[hash as usize % COLORS.len()]
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

pub fn backdrop_image(palette: &Palette) -> egui::ColorImage {
    const W: usize = 512;
    const H: usize = 320;
    let bg = [
        palette.background.r() as f32,
        palette.background.g() as f32,
        palette.background.b() as f32,
    ];
    let mut pixels = Vec::with_capacity(W * H);
    for y in 0..H {
        let v = y as f32 / (H - 1) as f32;
        for x in 0..W {
            let u = x as f32 / (W - 1) as f32;
            let axis = u * 0.5 + v * 0.866;
            let t = (axis / 1.366).clamp(0.0, 1.0);
            let mut color = if t <= 0.42 {
                mix(palette.backdrop_from, bg, t / 0.42)
            } else {
                mix(bg, palette.backdrop_to, (t - 0.42) / 0.58)
            };
            for (cx, cy, glow, alpha, radius) in palette.glows {
                let dx = u - cx;
                let dy = v - cy;
                let distance = (dx * dx + dy * dy).sqrt() / radius;
                if distance < 1.0 {
                    color = mix(color, glow, alpha * (1.0 - distance));
                }
            }
            pixels.push(Color32::from_rgb(
                color[0].clamp(0.0, 255.0) as u8,
                color[1].clamp(0.0, 255.0) as u8,
                color[2].clamp(0.0, 255.0) as u8,
            ));
        }
    }
    egui::ColorImage::new([W, H], pixels)
}

pub fn backdrop_texture(ctx: &Context, palette: &Palette, name: &str) -> egui::TextureHandle {
    ctx.load_texture(name, backdrop_image(palette), egui::TextureOptions::LINEAR)
}

pub fn paint_backdrop(ctx: &Context, texture: &egui::TextureHandle, rect: Rect) {
    ctx.layer_painter(egui::LayerId::background()).image(
        texture.id(),
        rect,
        Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0)),
        Color32::WHITE,
    );
}

const FAMILY_SEMIBOLD: &str = "geist-semibold";
const FAMILY_BOLD: &str = "geist-bold";

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(FAMILY_SEMIBOLD.into()))
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(FAMILY_BOLD.into()))
}

/// Small uppercase label with wide tracking.
pub fn eyebrow(ui: &mut Ui, text: &str, color: Color32) {
    let mut job = egui::text::LayoutJob::default();
    job.append(
        &text.to_uppercase(),
        0.0,
        egui::TextFormat {
            font_id: bold(10.0),
            color,
            extra_letter_spacing: 1.7,
            ..Default::default()
        },
    );
    ui.label(job);
}

/// Small outlined pill.
pub fn badge(ui: &mut Ui, text: &str, color: Color32) {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), bold(9.5), color);
    let padding = Vec2::new(9.0, 4.0);
    let size = galley.size() + padding * 2.0;
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let radius = CornerRadius::same((size.y / 2.0).round() as u8);
    let tint = |alpha: u8| Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha);
    ui.painter().rect_filled(rect, radius, tint(24));
    ui.painter().rect_stroke(
        rect,
        radius,
        Stroke::new(1.0_f32, tint(96)),
        StrokeKind::Inside,
    );
    ui.painter().galley(rect.min + padding, galley, color);
}

fn primary_gradient(palette: &Palette, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let (from, to, span) = if t <= 0.65 {
        (palette.primary_a, palette.primary_b, 0.65)
    } else {
        (palette.primary_b, palette.primary_c, 0.35)
    };
    let k = if t <= 0.65 {
        t / span
    } else {
        (t - 0.65) / span
    };
    let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * k).round() as u8;
    Color32::from_rgb(
        mix(from.r(), to.r()),
        mix(from.g(), to.g()),
        mix(from.b(), to.b()),
    )
}

fn pill_mesh(rect: Rect, radius_px: f32, color_at: impl Fn(f32) -> Color32) -> egui::Mesh {
    let radius = radius_px.min(rect.width() / 2.0).max(0.0);
    let steps = (rect.width().round() as usize).clamp(64, 256);
    let mut mesh = egui::Mesh::default();
    for step in 0..=steps {
        let t = step as f32 / steps as f32;
        let x = rect.left() + rect.width() * t;
        let dx = if x < rect.left() + radius {
            (rect.left() + radius) - x
        } else if x > rect.right() - radius {
            x - (rect.right() - radius)
        } else {
            0.0
        };
        let half = if radius <= 0.0 || dx >= radius {
            0.0
        } else {
            (radius * radius - dx * dx).sqrt()
        };
        let color = color_at(t);
        mesh.vertices.push(egui::epaint::Vertex {
            pos: Pos2::new(x, rect.center().y - half),
            uv: egui::epaint::WHITE_UV,
            color,
        });
        mesh.vertices.push(egui::epaint::Vertex {
            pos: Pos2::new(x, rect.center().y + half),
            uv: egui::epaint::WHITE_UV,
            color,
        });
        if step > 0 {
            let base = (step as u32 - 1) * 2;
            mesh.add_triangle(base, base + 1, base + 2);
            mesh.add_triangle(base + 1, base + 3, base + 2);
        }
    }
    mesh
}

fn pill_fill(painter: &Painter, rect: Rect, radius_px: f32, color_at: impl Fn(f32) -> Color32) {
    painter.add(egui::Shape::mesh(pill_mesh(rect, radius_px, color_at)));
}

fn pill_shadow(painter: &Painter, rect: Rect, radius_px: f32, color: Color32, drop: f32) {
    for (index, scale) in [1.0_f32, 0.7, 0.45].iter().enumerate() {
        let spread = 14.0 * scale;
        let alpha = (color.a() as f32 * (0.30 - index as f32 * 0.05)).round() as u8;
        let shadow = Rect::from_min_max(
            Pos2::new(rect.left() - spread * 0.25, rect.top() + drop * scale),
            Pos2::new(
                rect.right() + spread * 0.25,
                rect.bottom() + drop * scale + spread * 0.35,
            ),
        );
        painter.rect_filled(
            shadow,
            CornerRadius::same((radius_px + spread * 0.30) as u8),
            Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha),
        );
    }
}

pub fn glass_edge(painter: &Painter, rect: Rect, radius: f32, palette: &Palette) {
    let inset = radius.max(2.0);
    painter.line_segment(
        [
            Pos2::new(rect.left() + inset, rect.top() + 0.5),
            Pos2::new(rect.right() - inset, rect.top() + 0.5),
        ],
        Stroke::new(1.0_f32, palette.glass_top),
    );
    painter.line_segment(
        [
            Pos2::new(rect.left() + inset, rect.bottom() - 0.5),
            Pos2::new(rect.right() - inset, rect.bottom() - 0.5),
        ],
        Stroke::new(1.0_f32, palette.glass_bottom),
    );
}

/// Primary or secondary pill button.
pub fn pill_button(ui: &mut Ui, label: &str, primary: bool) -> Response {
    let palette = palette_of(ui.ctx());
    let font = semibold(13.0);
    let text_color = if primary {
        palette.primary_text
    } else {
        palette.text
    };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, text_color);
    let height = 36.0;
    let size = Vec2::new(galley.size().x + 40.0, height);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let enabled = ui.is_enabled();
    let painter = ui.painter();
    let hovered = response.hovered() && enabled;
    let body = rect.translate(Vec2::new(0.0, if hovered { -2.0 } else { 0.0 }));
    let radius_px = size.y / 2.0;
    let radius = CornerRadius::same(radius_px.round() as u8);
    if !enabled {
        painter.rect_filled(
            body,
            radius,
            Color32::from_rgba_unmultiplied(
                palette.muted.r(),
                palette.muted.g(),
                palette.muted.b(),
                26,
            ),
        );
    } else if primary {
        let glow = if hovered {
            Color32::from_rgba_unmultiplied(
                palette.accent_bright.r(),
                palette.accent_bright.g(),
                palette.accent_bright.b(),
                100,
            )
        } else {
            Color32::from_rgba_unmultiplied(
                palette.accent.r(),
                palette.accent.g(),
                palette.accent.b(),
                62,
            )
        };
        pill_shadow(painter, body, radius_px, glow, 6.0);
        pill_fill(painter, body, radius_px, |t| primary_gradient(&palette, t));
        glass_edge(painter, body, radius_px, &palette);
        painter.rect_stroke(
            body,
            radius,
            Stroke::new(1.0_f32, palette.primary_edge),
            StrokeKind::Inside,
        );
    } else {
        let (from, to) = if hovered {
            (
                Color32::from_rgba_unmultiplied(255, 255, 255, 20),
                Color32::from_rgba_unmultiplied(255, 255, 255, 12),
            )
        } else if palette.dark {
            (
                Color32::from_rgba_unmultiplied(235, 220, 255, 24),
                Color32::from_rgba_unmultiplied(227, 246, 255, 14),
            )
        } else {
            (
                Color32::from_rgba_unmultiplied(70, 50, 130, 14),
                Color32::from_rgba_unmultiplied(50, 110, 120, 8),
            )
        };
        pill_fill(painter, body, radius_px, |t| {
            let blend = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
            Color32::from_rgba_unmultiplied(
                blend(from.r(), to.r()),
                blend(from.g(), to.g()),
                blend(from.b(), to.b()),
                blend(from.a(), to.a()),
            )
        });
        glass_edge(painter, body, radius_px, &palette);
        painter.rect_stroke(
            body,
            radius,
            Stroke::new(
                1.0_f32,
                if hovered {
                    palette.border_bright
                } else {
                    palette.border
                },
            ),
            StrokeKind::Inside,
        );
    }
    let color = if enabled { text_color } else { palette.muted };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), semibold(13.0), color);
    painter.galley(body.center() - galley.size() / 2.0, galley, color);
    response
}

/// Pill-shaped navigation entry. `active` marks the current screen.
pub fn nav_link(ui: &mut Ui, label: &str, active: bool) -> Response {
    let palette = palette_of(ui.ctx());
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), semibold(13.0), palette.muted);
    let padding = Vec2::new(12.0, 7.0);
    let size = galley.size() + padding * 2.0;
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let radius = CornerRadius::same((size.y / 2.0).round() as u8);
    if active {
        ui.painter().rect_filled(
            rect,
            radius,
            Color32::from_rgba_unmultiplied(
                palette.accent.r(),
                palette.accent.g(),
                palette.accent.b(),
                40,
            ),
        );
    } else if response.hovered() {
        ui.painter().rect_filled(rect, radius, palette.hover);
    }
    let color = if active || response.hovered() {
        palette.text
    } else {
        palette.muted
    };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), semibold(13.0), color);
    ui.painter().galley(rect.min + padding, galley, color);
    response
}

/// Pill navigation entry with a vector icon. Empty label gives an icon-only control.
pub fn nav_link_icon(ui: &mut Ui, icon: crate::icons::Icon, label: &str, active: bool) -> Response {
    let palette = palette_of(ui.ctx());
    let icon_size = 15.0;
    let gap = if label.is_empty() { 0.0 } else { 7.0 };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), semibold(13.0), palette.muted);
    let text_width = if label.is_empty() {
        0.0
    } else {
        galley.size().x
    };
    let padding = Vec2::new(11.0, 7.0);
    let height = galley.size().y.max(icon_size) + padding.y * 2.0;
    let size = Vec2::new(icon_size + gap + text_width + padding.x * 2.0, height);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let radius = CornerRadius::same((size.y / 2.0).round() as u8);
    if active {
        ui.painter().rect_filled(
            rect,
            radius,
            Color32::from_rgba_unmultiplied(
                palette.accent.r(),
                palette.accent.g(),
                palette.accent.b(),
                40,
            ),
        );
    } else if response.hovered() {
        ui.painter().rect_filled(rect, radius, palette.hover);
    }
    let color = if active || response.hovered() {
        palette.text
    } else {
        palette.muted
    };
    let icon_rect = Rect::from_min_size(
        Pos2::new(rect.left() + padding.x, rect.center().y - icon_size / 2.0),
        Vec2::splat(icon_size),
    );
    crate::icons::paint(ui.painter(), icon_rect, icon, color);
    if !label.is_empty() {
        let color_galley = ui
            .painter()
            .layout_no_wrap(label.to_owned(), semibold(13.0), color);
        let pos = Pos2::new(
            icon_rect.right() + gap,
            rect.center().y - color_galley.size().y / 2.0,
        );
        ui.painter().galley(pos, color_galley, color);
    }
    response
}

/// Row used in lists: translucent fill, accent bar when selected.
pub fn row_widget(ui: &mut Ui, label: &str, active: bool, accent: Color32) -> Response {
    let palette = palette_of(ui.ctx());
    let row_height = 34.0;
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, row_height), Sense::click());
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let radius = CornerRadius::same(12);
    if active {
        ui.painter().rect_filled(
            rect,
            radius,
            Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 34),
        );
        ui.painter().rect_stroke(
            rect,
            radius,
            Stroke::new(1.0_f32, accent),
            StrokeKind::Inside,
        );
    } else if response.hovered() {
        ui.painter().rect_filled(rect, radius, palette.hover);
    }
    let color = if active {
        palette.text
    } else if response.hovered() {
        palette.text
    } else {
        palette.muted
    };
    let galley = ui.painter().layout(
        label.to_owned(),
        semibold(13.0),
        color,
        (width - 24.0).max(40.0),
    );
    let pos = Pos2::new(rect.left() + 12.0, rect.center().y - galley.size().y / 2.0);
    ui.painter().galley(pos, galley, color);
    response
}

#[derive(Clone, Copy)]
pub enum WindowGlyph {
    Minimize,
    Maximize,
    Restore,
    Close,
}

pub fn window_control(ui: &mut Ui, glyph: WindowGlyph) -> Response {
    let palette = palette_of(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(Vec2::new(34.0, 24.0), Sense::click());
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let painter = ui.painter();
    if response.hovered() {
        let fill = match glyph {
            WindowGlyph::Close => Color32::from_rgba_unmultiplied(255, 181, 103, 46),
            _ => palette.hover,
        };
        painter.rect_filled(rect, CornerRadius::same(7), fill);
    }
    let color = match glyph {
        WindowGlyph::Close if response.hovered() => palette.orange,
        _ if response.hovered() => palette.text,
        _ => palette.muted,
    };
    let stroke = Stroke::new(1.25_f32, color);
    let c = rect.center();
    let half = 4.5_f32;
    match glyph {
        WindowGlyph::Minimize => {
            painter.line_segment(
                [
                    Pos2::new(c.x - half, c.y + 0.5),
                    Pos2::new(c.x + half, c.y + 0.5),
                ],
                stroke,
            );
        }
        WindowGlyph::Maximize => {
            let box_rect = Rect::from_center_size(c, Vec2::splat(half * 2.0 - 1.0));
            painter.rect_stroke(box_rect, CornerRadius::ZERO, stroke, StrokeKind::Inside);
        }
        WindowGlyph::Restore => {
            let back = Rect::from_center_size(c + Vec2::new(1.5, -1.5), Vec2::splat(7.0));
            let front = Rect::from_center_size(c + Vec2::new(-1.5, 1.5), Vec2::splat(7.0));
            painter.rect_stroke(back, CornerRadius::ZERO, stroke, StrokeKind::Inside);
            painter.rect_stroke(front, CornerRadius::ZERO, stroke, StrokeKind::Inside);
        }
        WindowGlyph::Close => {
            painter.line_segment(
                [
                    Pos2::new(c.x - half, c.y - half),
                    Pos2::new(c.x + half, c.y + half),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(c.x + half, c.y - half),
                    Pos2::new(c.x - half, c.y + half),
                ],
                stroke,
            );
        }
    }
    response
}

pub fn themed_card_frame(ctx: &Context) -> Frame {
    let palette = palette_of(ctx);
    Frame::new()
        .fill(palette.surface)
        .corner_radius(CornerRadius::same(24))
        .stroke(Stroke::new(1.0_f32, palette.border))
        .inner_margin(Margin::same(16))
}

pub fn themed_card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    themed_card_frame(ui.ctx()).show(ui, add).inner
}

fn install_fonts(context: &Context, font_size: f32, language: &str) {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        "geist".to_owned(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/fonts/Geist-Regular.ttf"
        ))),
    );
    fonts.font_data.insert(
        FAMILY_SEMIBOLD.to_owned(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/fonts/Geist-SemiBold.ttf"
        ))),
    );
    fonts.font_data.insert(
        FAMILY_BOLD.to_owned(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/fonts/Geist-Bold.ttf"
        ))),
    );
    fonts
        .families
        .entry(FontFamily::Proportional)
        .or_default()
        .insert(0, "geist".to_owned());
    fonts.families.insert(
        FontFamily::Name(FAMILY_SEMIBOLD.into()),
        vec![FAMILY_SEMIBOLD.to_owned(), "geist".to_owned()],
    );
    fonts.families.insert(
        FontFamily::Name(FAMILY_BOLD.into()),
        vec![FAMILY_BOLD.to_owned(), "geist".to_owned()],
    );
    append_system_fonts(&mut fonts, language);
    context.set_fonts(fonts);

    let mut style = (*context.style()).clone();
    use egui::{FontFamily as Family, TextStyle};
    style.text_styles.insert(
        TextStyle::Body,
        FontId::new(font_size, Family::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Button,
        FontId::new(font_size - 1.0, Family::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Small,
        FontId::new(font_size - 3.0, Family::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Heading,
        FontId::new(font_size + 8.0, Family::Name(FAMILY_BOLD.into())),
    );
    style.text_styles.insert(
        TextStyle::Monospace,
        FontId::new(font_size, Family::Monospace),
    );
    context.set_style(style);
}

/// Adds system fonts that cover Arabic, Indic, East Asian, and Thai scripts.
fn append_system_fonts(fonts: &mut FontDefinitions, language: &str) {
    #[cfg(target_os = "android")]
    {
        let _ = language;
        // Android ships Noto fonts in /system/fonts.
        // Recent Android images ship variable fonts named `*-VF.ttf` for some
        // scripts, so each script lists the file names to try in order.
        for (name, files) in [
            (
                "android-arabic",
                &[
                    "NotoNaskhArabic-Regular.ttf",
                    "NotoNaskhArabicUI-Regular.ttf",
                ][..],
            ),
            (
                "android-devanagari",
                &[
                    "NotoSansDevanagari-Regular.ttf",
                    "NotoSansDevanagari-VF.ttf",
                ][..],
            ),
            (
                "android-bengali",
                &["NotoSansBengali-Regular.ttf", "NotoSansBengali-VF.ttf"][..],
            ),
            ("android-thai", &["NotoSansThai-Regular.ttf"][..]),
            ("android-cjk", &["NotoSansCJK-Regular.ttc"][..]),
        ] {
            let Some(bytes) = files
                .iter()
                .find_map(|file| std::fs::read(format!("/system/fonts/{file}")).ok())
            else {
                continue;
            };
            fonts
                .font_data
                .insert(name.to_owned(), Arc::new(FontData::from_owned(bytes)));
            fonts
                .families
                .entry(FontFamily::Proportional)
                .or_default()
                .push(name.to_owned());
        }
    }
    #[cfg(not(target_os = "android"))]
    {
        let Some(root) = std::env::var_os("SystemRoot") else {
            return;
        };
        let root = std::path::Path::new(&root).join("Fonts");
        let mut candidates = [
            ("windows-segoe", "segoeui.ttf", 0),
            ("windows-nirmala", "Nirmala.ttc", 0),
            ("windows-yahei", "msyh.ttc", 0),
            ("windows-yu-gothic", "YuGothR.ttc", 0),
            ("windows-malgun", "malgun.ttf", 0),
            ("windows-leelawadee", "LeelawUI.ttf", 0),
        ];
        let preferred = match language {
            "ja" => "windows-yu-gothic",
            "ko" => "windows-malgun",
            "th" => "windows-leelawadee",
            "zh" => "windows-yahei",
            _ => "windows-segoe",
        };
        candidates.sort_by_key(|(name, _, _)| *name != preferred);
        for (name, file, index) in candidates {
            let Ok(bytes) = std::fs::read(root.join(file)) else {
                continue;
            };
            let mut data = FontData::from_owned(bytes);
            data.index = index;
            fonts.font_data.insert(name.to_owned(), Arc::new(data));
            for family in fonts.families.values_mut() {
                family.push(name.to_owned());
            }
        }
    }
}

/// Applies palette, fonts and spacing when the theme or language changes.
pub fn apply(context: &Context, palette: &Palette, font_size: f32, language: &str) {
    install_fonts(context, font_size, language);
    install(context, palette);
}
