//! Vector icons and offline site badges drawn with egui shapes.

use eframe::egui::{
    Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Shape, Stroke, Vec2,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Note,
    Search,
    Lock,
    Settings,
    Backups,
    Profiles,
    Star,
    Pin,
    Copy,
    Shield,
    Plus,
    Import,
    ChevronLeft,
    ChevronRight,
    Sort,
    Palette,
    File,
    Image,
    Archive,
}

struct Pen<'a> {
    painter: &'a Painter,
    rect: Rect,
    color: Color32,
    width: f32,
}

impl Pen<'_> {
    fn p(&self, x: f32, y: f32) -> Pos2 {
        Pos2::new(
            self.rect.left() + x / 16.0 * self.rect.width(),
            self.rect.top() + y / 16.0 * self.rect.height(),
        )
    }
    fn stroke(&self) -> Stroke {
        Stroke::new(self.width, self.color)
    }
    fn line(&self, points: &[(f32, f32)]) {
        let pts: Vec<Pos2> = points.iter().map(|(x, y)| self.p(*x, *y)).collect();
        self.painter.add(Shape::line(pts, self.stroke()));
    }
    fn closed(&self, points: &[(f32, f32)]) {
        let pts: Vec<Pos2> = points.iter().map(|(x, y)| self.p(*x, *y)).collect();
        self.painter.add(Shape::closed_line(pts, self.stroke()));
    }
    fn circle(&self, x: f32, y: f32, radius: f32, filled: bool) {
        let r = radius / 16.0 * self.rect.width();
        if filled {
            self.painter.circle_filled(self.p(x, y), r, self.color);
        } else {
            self.painter.circle_stroke(self.p(x, y), r, self.stroke());
        }
    }
    fn rect(&self, x0: f32, y0: f32, x1: f32, y1: f32, filled: bool) {
        let rect = Rect::from_min_max(self.p(x0, y0), self.p(x1, y1));
        if filled {
            self.painter
                .rect_filled(rect, CornerRadius::same(2), self.color);
        } else {
            self.painter.rect_stroke(
                rect,
                CornerRadius::same(2),
                self.stroke(),
                eframe::egui::StrokeKind::Inside,
            );
        }
    }
    fn arc(&self, cx: f32, cy: f32, radius: f32, from: f32, to: f32) {
        let steps = 14;
        let mut pts = Vec::new();
        for step in 0..=steps {
            let angle = from + (to - from) * step as f32 / steps as f32;
            pts.push((cx + radius * angle.cos(), cy + radius * angle.sin()));
        }
        let pts: Vec<Pos2> = pts.iter().map(|(x, y)| self.p(*x, *y)).collect();
        self.painter.add(Shape::line(pts, self.stroke()));
    }
}

pub fn paint(painter: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let pen = Pen {
        painter,
        rect,
        color,
        width: (rect.width() / 16.0 * 1.45).clamp(1.15, 2.4),
    };
    match icon {
        Icon::Note => {
            pen.rect(4.0, 2.5, 12.0, 13.5, false);
            pen.line(&[(6.2, 6.0), (9.8, 6.0)]);
            pen.line(&[(6.2, 8.4), (9.8, 8.4)]);
            pen.line(&[(6.2, 10.8), (8.6, 10.8)]);
        }
        Icon::Search => {
            pen.circle(7.0, 7.0, 4.1, false);
            pen.line(&[(10.2, 10.2), (13.6, 13.6)]);
        }
        Icon::Lock => {
            pen.rect(4.0, 7.4, 12.0, 13.8, false);
            pen.arc(
                8.0,
                7.4,
                2.8,
                std::f32::consts::PI,
                std::f32::consts::PI * 2.0,
            );
            pen.circle(8.0, 10.6, 0.9, true);
        }
        Icon::Settings => {
            pen.circle(8.0, 8.0, 2.2, false);
            for index in 0..8 {
                let angle = index as f32 * std::f32::consts::PI / 4.0;
                pen.line(&[
                    (8.0 + 4.4 * angle.cos(), 8.0 + 4.4 * angle.sin()),
                    (8.0 + 6.4 * angle.cos(), 8.0 + 6.4 * angle.sin()),
                ]);
            }
        }
        Icon::Backups => {
            pen.arc(8.0, 5.0, 4.2, 0.0, std::f32::consts::PI);
            pen.line(&[(3.8, 5.0), (3.8, 12.0)]);
            pen.line(&[(12.2, 5.0), (12.2, 12.0)]);
            pen.arc(8.0, 8.0, 4.2, 0.0, std::f32::consts::PI);
            pen.arc(8.0, 12.0, 4.2, 0.0, std::f32::consts::PI);
        }
        Icon::Profiles => {
            pen.circle(6.0, 5.6, 2.3, false);
            pen.arc(
                6.0,
                13.6,
                3.8,
                std::f32::consts::PI * 1.08,
                std::f32::consts::PI * 1.92,
            );
            pen.circle(11.4, 6.4, 1.8, false);
            pen.arc(
                11.4,
                12.8,
                3.0,
                std::f32::consts::PI * 1.12,
                std::f32::consts::PI * 1.92,
            );
        }
        Icon::Star => {
            let mut pts = Vec::new();
            for index in 0..10 {
                let angle =
                    -std::f32::consts::FRAC_PI_2 + index as f32 * std::f32::consts::PI / 5.0;
                let radius = if index % 2 == 0 { 6.2 } else { 2.8 };
                pts.push((8.0 + radius * angle.cos(), 8.2 + radius * angle.sin()));
            }
            pen.closed(&pts);
        }
        Icon::Pin => {
            pen.circle(8.0, 6.0, 2.6, false);
            pen.line(&[(8.0, 8.6), (8.0, 14.0)]);
        }
        Icon::Copy => {
            pen.rect(5.4, 5.4, 13.0, 13.2, false);
            pen.line(&[(3.0, 10.6), (3.0, 2.8), (10.4, 2.8), (10.4, 5.4)]);
        }
        Icon::Shield => {
            pen.closed(&[
                (8.0, 2.0),
                (13.0, 4.0),
                (12.4, 9.4),
                (8.0, 14.0),
                (3.6, 9.4),
                (3.0, 4.0),
            ]);
            pen.line(&[(5.6, 8.0), (7.4, 9.8), (10.6, 6.2)]);
        }
        Icon::Plus => {
            pen.line(&[(8.0, 3.2), (8.0, 12.8)]);
            pen.line(&[(3.2, 8.0), (12.8, 8.0)]);
        }
        Icon::Import => {
            pen.line(&[(8.0, 2.4), (8.0, 10.0)]);
            pen.line(&[(5.2, 7.4), (8.0, 10.2), (10.8, 7.4)]);
            pen.line(&[(3.0, 10.4), (3.0, 13.4), (13.0, 13.4), (13.0, 10.4)]);
        }
        Icon::ChevronLeft => {
            pen.line(&[(10.0, 3.4), (5.6, 8.0), (10.0, 12.6)]);
        }
        Icon::ChevronRight => {
            pen.line(&[(6.0, 3.4), (10.4, 8.0), (6.0, 12.6)]);
        }
        Icon::Sort => {
            pen.line(&[(5.0, 3.0), (5.0, 13.0)]);
            pen.line(&[(2.6, 10.6), (5.0, 13.2), (7.4, 10.6)]);
            pen.line(&[(9.6, 4.6), (13.6, 4.6)]);
            pen.line(&[(9.6, 8.0), (12.4, 8.0)]);
            pen.line(&[(9.6, 11.4), (11.2, 11.4)]);
        }
        Icon::Palette => {
            pen.circle(8.0, 8.0, 5.6, false);
            pen.circle(5.6, 6.8, 0.9, true);
            pen.circle(9.4, 5.8, 0.9, true);
            pen.circle(10.8, 9.0, 0.9, true);
            pen.circle(6.4, 10.2, 0.9, true);
        }
        Icon::File => {
            pen.closed(&[
                (4.0, 2.2),
                (9.4, 2.2),
                (12.4, 5.2),
                (12.4, 13.8),
                (4.0, 13.8),
            ]);
            pen.line(&[(9.4, 2.2), (9.4, 5.2), (12.4, 5.2)]);
        }
        Icon::Image => {
            pen.rect(2.8, 3.2, 13.2, 12.8, false);
            pen.circle(6.0, 6.4, 1.1, true);
            pen.line(&[
                (3.4, 11.6),
                (7.0, 8.2),
                (9.6, 10.4),
                (11.2, 9.0),
                (13.0, 10.8),
            ]);
        }
        Icon::Archive => {
            pen.rect(3.0, 4.4, 13.0, 13.6, false);
            pen.line(&[(2.4, 2.6), (13.6, 2.6), (13.6, 4.4), (2.4, 4.4), (2.4, 2.6)]);
            pen.line(&[(8.0, 4.4), (8.0, 7.0)]);
            pen.line(&[(6.6, 7.0), (9.4, 7.0), (9.4, 9.2), (6.6, 9.2), (6.6, 7.0)]);
            pen.line(&[(8.0, 9.2), (8.0, 11.4)]);
        }
    }
}

fn brand_color(name: &str) -> Color32 {
    const COLORS: [Color32; 10] = [
        Color32::from_rgb(0x7b, 0x4f, 0xd6),
        Color32::from_rgb(0x2f, 0x6f, 0xd6),
        Color32::from_rgb(0x1c, 0x8f, 0x69),
        Color32::from_rgb(0xd9, 0x7a, 0x2b),
        Color32::from_rgb(0xc0, 0x3e, 0x4c),
        Color32::from_rgb(0x0e, 0x8f, 0x8a),
        Color32::from_rgb(0x8a, 0x5c, 0x3c),
        Color32::from_rgb(0x5a, 0x67, 0xc9),
        Color32::from_rgb(0xa0, 0x4d, 0x8f),
        Color32::from_rgb(0x3d, 0x7a, 0x5f),
    ];
    let mut hash: u32 = 2166136261;
    for byte in name.bytes() {
        hash = (hash ^ u32::from(byte)).wrapping_mul(16777619);
    }
    COLORS[hash as usize % COLORS.len()]
}

/// Paints a local badge for well-known services, or a coloured monogram.
/// Everything is drawn offline from the site name and URL.
pub fn site_badge(painter: &Painter, rect: Rect, site: &str, url: &str) {
    let haystack = format!("{site} {url}").to_lowercase();
    let has = |word: &str| haystack.contains(word);
    let white = Color32::from_rgb(0xff, 0xff, 0xff);
    let dark = Color32::from_rgb(0x1b, 0x1d, 0x24);
    let size = rect.width();
    let bold = |scale: f32| {
        FontId::new(
            size * scale,
            eframe::egui::FontFamily::Name("geist-bold".into()),
        )
    };
    let centered = |text: &str, color: Color32, scale: f32| {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            text,
            bold(scale),
            color,
        );
    };
    let r = CornerRadius::same((size * 0.28).round() as u8);
    if has("google") || has("gmail") {
        painter.rect_filled(rect, r, white);
        centered("G", Color32::from_rgb(0x42, 0x85, 0xf4), 0.62);
        let dot = (size * 0.07).max(1.2);
        painter.circle_filled(
            rect.left_top() + Vec2::new(size * 0.2, size * 0.2),
            dot,
            Color32::from_rgb(0xea, 0x43, 0x35),
        );
        painter.circle_filled(
            rect.right_top() + Vec2::new(-size * 0.2, size * 0.2),
            dot,
            Color32::from_rgb(0xfb, 0xbc, 0x05),
        );
        painter.circle_filled(
            rect.right_bottom() + Vec2::new(-size * 0.2, -size * 0.2),
            dot,
            Color32::from_rgb(0x34, 0xa8, 0x53),
        );
    } else if has("github") {
        painter.rect_filled(rect, r, Color32::from_rgb(0x24, 0x29, 0x2f));
        painter.circle_filled(rect.center(), size * 0.3, white);
        let ear = size * 0.1;
        painter.add(Shape::convex_polygon(
            vec![
                rect.center() + Vec2::new(-size * 0.26, -size * 0.16),
                rect.center() + Vec2::new(-size * 0.12, -size * 0.3),
                rect.center() + Vec2::new(-size * 0.1, -size * 0.1),
            ],
            white,
            Stroke::NONE,
        ));
        painter.add(Shape::convex_polygon(
            vec![
                rect.center() + Vec2::new(size * 0.26, -size * 0.16),
                rect.center() + Vec2::new(size * 0.12, -size * 0.3),
                rect.center() + Vec2::new(size * 0.1, -size * 0.1),
            ],
            white,
            Stroke::NONE,
        ));
        let _ = ear;
    } else if has("microsoft") || has("outlook") || has("office") || has("live.com") {
        painter.rect_filled(rect, r, white);
        let gap = size * 0.05;
        let cell = size * 0.28;
        let center = rect.center();
        let quad = |dx: f32, dy: f32, color: Color32| {
            let c = center + Vec2::new(dx, dy);
            painter.rect_filled(
                Rect::from_center_size(c, Vec2::splat(cell)),
                CornerRadius::same(1),
                color,
            );
        };
        quad(
            -(cell + gap) / 2.0,
            -(cell + gap) / 2.0,
            Color32::from_rgb(0xf2, 0x50, 0x22),
        );
        quad(
            (cell + gap) / 2.0,
            -(cell + gap) / 2.0,
            Color32::from_rgb(0x7f, 0xba, 0x00),
        );
        quad(
            -(cell + gap) / 2.0,
            (cell + gap) / 2.0,
            Color32::from_rgb(0x00, 0xa4, 0xef),
        );
        quad(
            (cell + gap) / 2.0,
            (cell + gap) / 2.0,
            Color32::from_rgb(0xff, 0xb9, 0x00),
        );
    } else if has("apple") || has("icloud") {
        painter.rect_filled(rect, r, Color32::from_rgb(0xf5, 0xf5, 0xf7));
        painter.circle_filled(
            rect.center() + Vec2::new(0.0, size * 0.06),
            size * 0.27,
            dark,
        );
        painter.circle_filled(
            rect.center() + Vec2::new(size * 0.27, -size * 0.04),
            size * 0.1,
            Color32::from_rgb(0xf5, 0xf5, 0xf7),
        );
        painter.line_segment(
            [
                rect.center() + Vec2::new(size * 0.04, -size * 0.22),
                rect.center() + Vec2::new(size * 0.12, -size * 0.34),
            ],
            Stroke::new(size * 0.06, dark),
        );
    } else if has("amazon") {
        painter.rect_filled(rect, r, white);
        centered("a", dark, 0.62);
        let arc = vec![
            rect.center() + Vec2::new(-size * 0.26, size * 0.2),
            rect.center() + Vec2::new(0.0, size * 0.3),
            rect.center() + Vec2::new(size * 0.26, size * 0.2),
        ];
        painter.add(Shape::line(
            arc,
            Stroke::new((size * 0.07).max(1.2), Color32::from_rgb(0xff, 0x99, 0x00)),
        ));
    } else if has("facebook") {
        painter.rect_filled(rect, r, Color32::from_rgb(0x18, 0x77, 0xf2));
        centered("f", white, 0.68);
    } else if has("instagram") {
        painter.rect_filled(rect, r, Color32::from_rgb(0xe4, 0x40, 0x5f));
        let inner = rect.shrink(size * 0.22);
        painter.rect_stroke(
            inner,
            CornerRadius::same((size * 0.2) as u8),
            Stroke::new((size * 0.07).max(1.2), white),
            eframe::egui::StrokeKind::Inside,
        );
        painter.circle_stroke(
            rect.center(),
            size * 0.14,
            Stroke::new((size * 0.07).max(1.2), white),
        );
        painter.circle_filled(
            rect.center() + Vec2::new(size * 0.2, -size * 0.2),
            size * 0.04,
            white,
        );
    } else if has("twitter") || has("x.com") || site.eq_ignore_ascii_case("x") {
        painter.rect_filled(rect, r, Color32::from_rgb(0x0a, 0x0a, 0x0a));
        centered("X", white, 0.62);
    } else if has("netflix") {
        painter.rect_filled(rect, r, Color32::from_rgb(0x14, 0x14, 0x14));
        centered("N", Color32::from_rgb(0xe5, 0x09, 0x14), 0.68);
    } else if has("discord") {
        painter.rect_filled(rect, r, Color32::from_rgb(0x58, 0x65, 0xf2));
        centered("D", white, 0.62);
    } else if has("steam") {
        painter.rect_filled(rect, r, Color32::from_rgb(0x1b, 0x28, 0x38));
        painter.circle_filled(rect.center(), size * 0.24, white);
        painter.circle_filled(
            rect.center() + Vec2::new(size * 0.16, -size * 0.14),
            size * 0.11,
            Color32::from_rgb(0x1b, 0x28, 0x38),
        );
        painter.line_segment(
            [
                rect.center() + Vec2::new(-size * 0.16, size * 0.08),
                rect.center() + Vec2::new(size * 0.2, -size * 0.16),
            ],
            Stroke::new((size * 0.06).max(1.1), Color32::from_rgb(0x1b, 0x28, 0x38)),
        );
    } else if has("paypal") {
        painter.rect_filled(rect, r, Color32::from_rgb(0x00, 0x30, 0x87));
        centered("P", white, 0.68);
    } else if has("dropbox") {
        painter.rect_filled(rect, r, Color32::from_rgb(0x00, 0x61, 0xff));
        centered("D", white, 0.62);
    } else if has("linkedin") {
        painter.rect_filled(rect, r, Color32::from_rgb(0x0a, 0x66, 0xc2));
        centered("in", white, 0.56);
    } else if has("spotify") {
        painter.rect_filled(rect, r, Color32::from_rgb(0x1d, 0xb9, 0x54));
        for (offset, width) in [(-0.14_f32, 0.42_f32), (0.0, 0.34), (0.14, 0.24)] {
            let y = rect.center().y + offset * size;
            painter.line_segment(
                [
                    Pos2::new(rect.center().x - size * width * 0.5, y),
                    Pos2::new(rect.center().x + size * width * 0.5, y - size * 0.05),
                ],
                Stroke::new((size * 0.06).max(1.2), Color32::from_rgb(0x11, 0x16, 0x1a)),
            );
        }
    } else if has("reddit") {
        painter.rect_filled(rect, r, Color32::from_rgb(0xff, 0x45, 0x00));
        centered("R", white, 0.62);
    } else if has("twitch") {
        painter.rect_filled(rect, r, Color32::from_rgb(0x91, 0x46, 0xff));
        centered("T", white, 0.62);
    } else if has("youtube") {
        painter.rect_filled(rect, r, Color32::from_rgb(0xff, 0x00, 0x00));
        let c = rect.center();
        painter.add(Shape::convex_polygon(
            vec![
                c + Vec2::new(-size * 0.13, -size * 0.16),
                c + Vec2::new(size * 0.17, 0.0),
                c + Vec2::new(-size * 0.13, size * 0.16),
            ],
            white,
            Stroke::NONE,
        ));
    } else if has("tiktok") {
        painter.rect_filled(rect, r, Color32::from_rgb(0x01, 0x01, 0x01));
        centered("T", Color32::from_rgb(0x25, 0xf4, 0xee), 0.64);
    } else if has("proton") {
        painter.rect_filled(rect, r, Color32::from_rgb(0x6d, 0x4a, 0xff));
        centered("P", white, 0.68);
    } else if has("whatsapp") {
        painter.rect_filled(rect, r, Color32::from_rgb(0x25, 0xd3, 0x66));
        painter.circle_stroke(
            rect.center(),
            size * 0.26,
            Stroke::new((size * 0.07).max(1.2), white),
        );
        centered("W", white, 0.4);
    } else if has("signal") {
        painter.rect_filled(rect, r, Color32::from_rgb(0x3a, 0x76, 0xf0));
        painter.circle_filled(rect.center(), size * 0.26, white);
        painter.circle_filled(
            rect.center() + Vec2::new(size * 0.07, size * 0.07),
            size * 0.26,
            Color32::from_rgb(0x3a, 0x76, 0xf0),
        );
    } else if has("notion") {
        painter.rect_filled(rect, r, white);
        painter.rect_stroke(
            rect.shrink(size * 0.14),
            CornerRadius::same(4),
            Stroke::new((size * 0.06).max(1.2), dark),
            eframe::egui::StrokeKind::Inside,
        );
        centered("N", dark, 0.5);
    } else if has("openai") || has("chatgpt") {
        painter.rect_filled(rect, r, Color32::from_rgb(0x10, 0xa3, 0x7f));
        centered("AI", white, 0.46);
    } else {
        let letter = site
            .trim()
            .chars()
            .find(|c| c.is_alphanumeric())
            .map(|c| c.to_uppercase().collect::<String>())
            .unwrap_or_else(|| "?".into());
        painter.rect_filled(rect, r, brand_color(&site.to_lowercase()));
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            letter,
            FontId::proportional(size * 0.48),
            white,
        );
    }
}
