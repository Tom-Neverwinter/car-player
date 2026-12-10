//! Clean, minimal geometric icons and faceted crystalline emblem painted with `egui::Painter`.

use egui::{Color32, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, Vec2};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Play,
    Pause,
    Prev,
    Next,
    Shuffle,
    Repeat,
    RepeatOne,
    ThumbUp,
    ThumbDown,
    Snow,
    Note,
    Album,
    Artist,
    Folder,
    Playlist,
    Queue,
    Settings,
    Search,
    Back,
    Plus,
    Close,
    More,
}

/// Faceted translucent white & glacier-blue crystalline prism emblem (used only on bootup splash & app icon).
pub fn paint_crystal_emblem(p: &Painter, center: Pos2, size: f32, alpha: f32) {
    let a = |v: f32| (v * alpha).round().clamp(0.0, 255.0) as u8;
    let r = size * 0.46;

    // Soft ambient ice-blue refraction aura
    p.circle_filled(center, r * 1.15, Color32::from_rgba_unmultiplied(145, 196, 252, a(22.0)));

    // Outer hexagonal faceted ice crystal vertices (elongated vertical crystal)
    let top = Pos2::new(center.x, center.y - r);
    let up_r = Pos2::new(center.x + r * 0.76, center.y - r * 0.42);
    let dn_r = Pos2::new(center.x + r * 0.76, center.y + r * 0.42);
    let bot = Pos2::new(center.x, center.y + r);
    let dn_l = Pos2::new(center.x - r * 0.76, center.y + r * 0.42);
    let up_l = Pos2::new(center.x - r * 0.76, center.y - r * 0.42);

    // Inner prism ridge points (slightly asymmetric toward right to form a subtle crystalline play-prism)
    let apex = Pos2::new(center.x + r * 0.34, center.y);
    let ridge_u = Pos2::new(center.x - r * 0.24, center.y - r * 0.38);
    let ridge_d = Pos2::new(center.x - r * 0.24, center.y + r * 0.38);

    // Back translucent glacier-blue crystal body
    p.add(Shape::convex_polygon(
        vec![top, up_r, dn_r, bot, dn_l, up_l],
        Color32::from_rgba_unmultiplied(128, 184, 248, a(38.0)),
        Stroke::new(1.1, Color32::from_rgba_unmultiplied(195, 226, 255, a(115.0))),
    ));

    // Upper-left specular lit facet (crisp translucent white)
    p.add(Shape::convex_polygon(
        vec![top, ridge_u, up_l],
        Color32::from_rgba_unmultiplied(245, 251, 255, a(135.0)),
        Stroke::NONE,
    ));

    // Upper-right cool ice facet
    p.add(Shape::convex_polygon(
        vec![top, up_r, apex, ridge_u],
        Color32::from_rgba_unmultiplied(176, 216, 255, a(82.0)),
        Stroke::NONE,
    ));

    // Lower-right deep glacier facet
    p.add(Shape::convex_polygon(
        vec![apex, up_r, dn_r, bot, ridge_d],
        Color32::from_rgba_unmultiplied(110, 168, 238, a(58.0)),
        Stroke::NONE,
    ));

    // Lower-left mid-ice facet
    p.add(Shape::convex_polygon(
        vec![up_l, ridge_u, ridge_d, dn_l],
        Color32::from_rgba_unmultiplied(205, 230, 255, a(64.0)),
        Stroke::NONE,
    ));

    // Center pure-white illuminated prism core
    p.add(Shape::convex_polygon(
        vec![ridge_u, apex, ridge_d],
        Color32::from_rgba_unmultiplied(255, 255, 255, a(225.0)),
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, a(245.0))),
    ));

    // Crisp internal crystal facet ridge hairlines
    let ridge_stroke = Stroke::new(0.9, Color32::from_rgba_unmultiplied(235, 246, 255, a(120.0)));
    for (p0, p1) in [(top, ridge_u), (up_r, apex), (bot, ridge_d), (dn_l, ridge_d), (up_l, ridge_u)] {
        p.line_segment([p0, p1], ridge_stroke);
    }
}

pub fn paint_icon(p: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let c = rect.center();
    let s = rect.width().min(rect.height()) * 0.42;
    let sw = (s * 0.16).clamp(1.2, 2.0);
    let stroke = Stroke::new(sw, color);

    match icon {
        Icon::Play => {
            let pts = vec![
                Pos2::new(c.x - s * 0.48, c.y - s * 0.74),
                Pos2::new(c.x + s * 0.78, c.y),
                Pos2::new(c.x - s * 0.48, c.y + s * 0.74),
            ];
            p.add(Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        Icon::Pause => {
            let w = (s * 0.30).max(2.0);
            let h = s * 1.42;
            let gap = s * 0.40;
            p.rect_filled(Rect::from_center_size(Pos2::new(c.x - gap, c.y), Vec2::new(w, h)), w * 0.3, color);
            p.rect_filled(Rect::from_center_size(Pos2::new(c.x + gap, c.y), Vec2::new(w, h)), w * 0.3, color);
        }
        Icon::Prev => {
            p.rect_filled(
                Rect::from_center_size(Pos2::new(c.x - s * 0.66, c.y), Vec2::new(sw * 1.15, s * 1.32)),
                1.0,
                color,
            );
            let pts = vec![
                Pos2::new(c.x + s * 0.68, c.y - s * 0.66),
                Pos2::new(c.x - s * 0.38, c.y),
                Pos2::new(c.x + s * 0.68, c.y + s * 0.66),
            ];
            p.add(Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        Icon::Next => {
            p.rect_filled(
                Rect::from_center_size(Pos2::new(c.x + s * 0.66, c.y), Vec2::new(sw * 1.15, s * 1.32)),
                1.0,
                color,
            );
            let pts = vec![
                Pos2::new(c.x - s * 0.68, c.y - s * 0.66),
                Pos2::new(c.x + s * 0.38, c.y),
                Pos2::new(c.x - s * 0.68, c.y + s * 0.66),
            ];
            p.add(Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        Icon::Shuffle => {
            p.line_segment([Pos2::new(c.x - s * 0.78, c.y - s * 0.44), Pos2::new(c.x + s * 0.56, c.y + s * 0.44)], stroke);
            p.line_segment([Pos2::new(c.x - s * 0.78, c.y + s * 0.44), Pos2::new(c.x + s * 0.56, c.y - s * 0.44)], stroke);
            for sign in [-1.0f32, 1.0] {
                let tip = Pos2::new(c.x + s * 0.72, c.y + sign * s * 0.44);
                p.line_segment([tip, Pos2::new(tip.x - s * 0.30, tip.y - s * 0.22)], stroke);
                p.line_segment([tip, Pos2::new(tip.x - s * 0.30, tip.y + s * 0.22)], stroke);
            }
        }
        Icon::Repeat | Icon::RepeatOne => {
            let r = Rect::from_center_size(c, Vec2::new(s * 1.50, s * 1.0));
            p.rect_stroke(r, s * 0.40, stroke, StrokeKind::Middle);
            let tip = Pos2::new(c.x + s * 0.34, r.top());
            p.line_segment([tip, Pos2::new(tip.x - s * 0.26, tip.y - s * 0.22)], stroke);
            p.line_segment([tip, Pos2::new(tip.x - s * 0.26, tip.y + s * 0.22)], stroke);
            if icon == Icon::RepeatOne {
                p.line_segment([Pos2::new(c.x, c.y - s * 0.24), Pos2::new(c.x, c.y + s * 0.26)], stroke);
            }
        }
        Icon::ThumbUp => {
            let palm = vec![
                Pos2::new(c.x - s * 0.44, c.y - s * 0.08),
                Pos2::new(c.x - s * 0.06, c.y - s * 0.76),
                Pos2::new(c.x + s * 0.16, c.y - s * 0.70),
                Pos2::new(c.x + s * 0.10, c.y - s * 0.14),
                Pos2::new(c.x + s * 0.72, c.y - s * 0.14),
                Pos2::new(c.x + s * 0.58, c.y + s * 0.66),
                Pos2::new(c.x - s * 0.44, c.y + s * 0.66),
            ];
            p.add(Shape::closed_line(palm, stroke));
            p.line_segment([Pos2::new(c.x - s * 0.72, c.y - s * 0.08), Pos2::new(c.x - s * 0.72, c.y + s * 0.66)], stroke);
        }
        Icon::ThumbDown => {
            let palm = vec![
                Pos2::new(c.x - s * 0.44, c.y + s * 0.08),
                Pos2::new(c.x - s * 0.06, c.y + s * 0.76),
                Pos2::new(c.x + s * 0.16, c.y + s * 0.70),
                Pos2::new(c.x + s * 0.10, c.y + s * 0.14),
                Pos2::new(c.x + s * 0.72, c.y + s * 0.14),
                Pos2::new(c.x + s * 0.58, c.y - s * 0.66),
                Pos2::new(c.x - s * 0.44, c.y - s * 0.66),
            ];
            p.add(Shape::closed_line(palm, stroke));
            p.line_segment([Pos2::new(c.x - s * 0.72, c.y - s * 0.66), Pos2::new(c.x - s * 0.72, c.y + s * 0.08)], stroke);
        }
        Icon::Snow => {
            // Minimal crystalline diamond + soft motes (no stick-figure asterisk!)
            let diamond = vec![
                Pos2::new(c.x, c.y - s * 0.78),
                Pos2::new(c.x + s * 0.54, c.y),
                Pos2::new(c.x, c.y + s * 0.78),
                Pos2::new(c.x - s * 0.54, c.y),
            ];
            p.add(Shape::closed_line(diamond, stroke));
            p.circle_filled(Pos2::new(c.x + s * 0.64, c.y - s * 0.56), (s * 0.14).max(1.0), color);
            p.circle_filled(Pos2::new(c.x - s * 0.64, c.y + s * 0.52), (s * 0.11).max(0.9), color);
        }
        Icon::Note => {
            let left = Pos2::new(c.x - s * 0.36, c.y + s * 0.46);
            let right = Pos2::new(c.x + s * 0.40, c.y + s * 0.32);
            p.circle_filled(left, s * 0.25, color);
            p.circle_filled(right, s * 0.25, color);
            let top_l = Pos2::new(left.x + s * 0.20, c.y - s * 0.60);
            let top_r = Pos2::new(right.x + s * 0.20, c.y - s * 0.74);
            p.line_segment([Pos2::new(left.x + s * 0.20, left.y), top_l], stroke);
            p.line_segment([Pos2::new(right.x + s * 0.20, right.y), top_r], stroke);
            p.line_segment([top_l, top_r], Stroke::new(sw * 1.3, color));
        }
        Icon::Album => {
            let r = Rect::from_center_size(c, Vec2::splat(s * 1.48));
            p.rect_stroke(r, s * 0.20, stroke, StrokeKind::Middle);
            p.circle_stroke(c, s * 0.38, stroke);
        }
        Icon::Artist => {
            p.circle_stroke(Pos2::new(c.x, c.y - s * 0.32), s * 0.34, stroke);
            p.line_segment([Pos2::new(c.x - s * 0.66, c.y + s * 0.72), Pos2::new(c.x - s * 0.38, c.y + s * 0.24)], stroke);
            p.line_segment([Pos2::new(c.x - s * 0.38, c.y + s * 0.24), Pos2::new(c.x + s * 0.38, c.y + s * 0.24)], stroke);
            p.line_segment([Pos2::new(c.x + s * 0.38, c.y + s * 0.24), Pos2::new(c.x + s * 0.66, c.y + s * 0.72)], stroke);
        }
        Icon::Folder => {
            let pts = vec![
                Pos2::new(c.x - s * 0.80, c.y - s * 0.56),
                Pos2::new(c.x - s * 0.22, c.y - s * 0.56),
                Pos2::new(c.x - s * 0.04, c.y - s * 0.34),
                Pos2::new(c.x + s * 0.80, c.y - s * 0.34),
                Pos2::new(c.x + s * 0.80, c.y + s * 0.62),
                Pos2::new(c.x - s * 0.80, c.y + s * 0.62),
            ];
            p.add(Shape::closed_line(pts, stroke));
        }
        Icon::Playlist | Icon::Queue => {
            for (i, y) in [-0.52f32, 0.0, 0.52].into_iter().enumerate() {
                let left = if i == 0 { c.x - s * 0.28 } else { c.x - s * 0.76 };
                if i == 0 {
                    let tri = vec![
                        Pos2::new(c.x - s * 0.80, c.y + y * s - s * 0.20),
                        Pos2::new(c.x - s * 0.46, c.y + y * s),
                        Pos2::new(c.x - s * 0.80, c.y + y * s + s * 0.20),
                    ];
                    p.add(Shape::convex_polygon(tri, color, Stroke::NONE));
                }
                p.line_segment([Pos2::new(left, c.y + y * s), Pos2::new(c.x + s * 0.78, c.y + y * s)], stroke);
            }
        }
        Icon::Settings => {
            // Clean 3-slider EQ/settings icon (Poweramp style)
            for (dx, knob_y) in [(-0.52f32, -0.25f32), (0.0, 0.28), (0.52, -0.12)] {
                let x = c.x + dx * s;
                p.line_segment([Pos2::new(x, c.y - s * 0.72), Pos2::new(x, c.y + s * 0.72)], stroke);
                p.circle_filled(Pos2::new(x, c.y + knob_y * s), (s * 0.22).max(1.8), color);
            }
        }
        Icon::Search => {
            let rc = Pos2::new(c.x - s * 0.14, c.y - s * 0.14);
            p.circle_stroke(rc, s * 0.52, stroke);
            p.line_segment([rc + Vec2::splat(s * 0.37), Pos2::new(c.x + s * 0.76, c.y + s * 0.76)], stroke);
        }
        Icon::Back => {
            p.line_segment([Pos2::new(c.x + s * 0.68, c.y), Pos2::new(c.x - s * 0.62, c.y)], stroke);
            p.line_segment([Pos2::new(c.x - s * 0.64, c.y), Pos2::new(c.x - s * 0.12, c.y - s * 0.50)], stroke);
            p.line_segment([Pos2::new(c.x - s * 0.64, c.y), Pos2::new(c.x - s * 0.12, c.y + s * 0.50)], stroke);
        }
        Icon::Plus => {
            p.line_segment([Pos2::new(c.x - s * 0.56, c.y), Pos2::new(c.x + s * 0.56, c.y)], stroke);
            p.line_segment([Pos2::new(c.x, c.y - s * 0.56), Pos2::new(c.x, c.y + s * 0.56)], stroke);
        }
        Icon::Close => {
            p.line_segment([Pos2::new(c.x - s * 0.50, c.y - s * 0.50), Pos2::new(c.x + s * 0.50, c.y + s * 0.50)], stroke);
            p.line_segment([Pos2::new(c.x + s * 0.50, c.y - s * 0.50), Pos2::new(c.x - s * 0.50, c.y + s * 0.50)], stroke);
        }
        Icon::More => {
            let r = (s * 0.16).max(1.5);
            for dy in [-0.56f32, 0.0, 0.56] {
                p.circle_filled(Pos2::new(c.x, c.y + dy * s), r, color);
            }
        }
    }
}

/// Minimal borderless or subtle-glass vector icon button.
pub fn icon_button(ui: &mut Ui, icon: Icon, size: f32, bg: Color32, fg: Color32, rounding: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    if ui.is_rect_visible(rect) {
        let hover_wash = Color32::from_rgba_unmultiplied(255, 255, 255, if resp.is_pointer_button_down_on() { 26 } else { 14 });
        if bg != Color32::TRANSPARENT {
            ui.painter().rect_filled(rect, rounding, bg);
            if resp.hovered() {
                ui.painter().rect_filled(rect, rounding, hover_wash);
            }
        } else if resp.hovered() || resp.is_pointer_button_down_on() {
            ui.painter().rect_filled(rect, rounding, hover_wash);
        }
        let icon_col = if resp.hovered() && bg == Color32::TRANSPARENT {
            Color32::from_rgba_unmultiplied(
                fg.r().saturating_add(28),
                fg.g().saturating_add(28),
                fg.b().saturating_add(28),
                fg.a(),
            )
        } else {
            fg
        };
        paint_icon(ui.painter(), rect.shrink(size * 0.22), icon, icon_col);
    }
    resp
}
