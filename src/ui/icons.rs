use egui::{Color32, Pos2, Rect, Stroke, Ui, Vec2};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum IconKind {
    Library,
    General,
    Display,
    Video,
    Shortcuts,
    About,
    Plus,
    Folder,
    Search,
    Prev,
    Next,
    Play,
    Pause,
    Shuffle,
    VolumeOn,
    VolumeMuted,
    StarOutline,
    StarFilled,
    Keycap,
    Film,
    Photo,
    Playlist,
    Check,
    Trash,
    Edit,
}

/// Paint a crisp, minimalist vector icon centered in `rect`.
pub fn paint_icon(ui: &Ui, rect: Rect, kind: IconKind, color: Color32) {
    let p = ui.painter();
    let c = rect.center();
    let s = rect.width().min(rect.height());
    let r = s * 0.42;
    let stroke = Stroke::new((s * 0.095).clamp(1.25, 2.0), color);

    match kind {
        IconKind::Library => {
            let gap = s * 0.08;
            let cell = (r * 2.0 - gap) * 0.5;
            let x0 = c.x - r;
            let y0 = c.y - r;
            let cr = egui::CornerRadius::same(2);
            for gx in 0..2 {
                for gy in 0..2 {
                    let min = Pos2::new(
                        x0 + (gx as f32) * (cell + gap),
                        y0 + (gy as f32) * (cell + gap),
                    );
                    p.rect_stroke(
                        Rect::from_min_size(min, Vec2::splat(cell)),
                        cr,
                        stroke,
                        egui::StrokeKind::Inside,
                    );
                }
            }
        }
        IconKind::General => {
            // Three horizontal sliders with knobs (clean tactile settings glyph)
            for (i, knob_t) in [(-0.55_f32, 0.30_f32), (0.0, 0.72), (0.55, 0.45)] {
                let y = c.y + i * r;
                let x_l = c.x - r;
                let x_r = c.x + r;
                let kx = x_l + (x_r - x_l) * knob_t;
                p.line_segment([Pos2::new(x_l, y), Pos2::new(x_r, y)], stroke);
                p.circle_filled(Pos2::new(kx, y), s * 0.11, color);
            }
        }
        IconKind::Display => {
            let screen = Rect::from_min_max(
                Pos2::new(c.x - r, c.y - r * 0.82),
                Pos2::new(c.x + r, c.y + r * 0.45),
            );
            p.rect_stroke(
                screen,
                egui::CornerRadius::same(2),
                stroke,
                egui::StrokeKind::Inside,
            );
            p.line_segment(
                [
                    Pos2::new(c.x, c.y + r * 0.45),
                    Pos2::new(c.x, c.y + r * 0.88),
                ],
                stroke,
            );
            p.line_segment(
                [
                    Pos2::new(c.x - r * 0.52, c.y + r * 0.88),
                    Pos2::new(c.x + r * 0.52, c.y + r * 0.88),
                ],
                stroke,
            );
        }
        IconKind::Video => {
            let frame = Rect::from_center_size(c, Vec2::new(r * 2.0, r * 1.6));
            p.rect_stroke(
                frame,
                egui::CornerRadius::same(3),
                stroke,
                egui::StrokeKind::Inside,
            );
            let tri = vec![
                Pos2::new(c.x - r * 0.28, c.y - r * 0.36),
                Pos2::new(c.x + r * 0.42, c.y),
                Pos2::new(c.x - r * 0.28, c.y + r * 0.36),
            ];
            p.add(egui::Shape::convex_polygon(tri, color, Stroke::NONE));
        }
        IconKind::Shortcuts => {
            // Minimal keycap with corner bevel
            let outer = Rect::from_center_size(c, Vec2::splat(r * 1.9));
            p.rect_stroke(
                outer,
                egui::CornerRadius::same(3),
                stroke,
                egui::StrokeKind::Inside,
            );
            let inner = Rect::from_center_size(
                Pos2::new(c.x, c.y - r * 0.08),
                Vec2::splat(r * 0.72),
            );
            p.rect_stroke(
                inner,
                egui::CornerRadius::same(1),
                stroke,
                egui::StrokeKind::Inside,
            );
        }
        IconKind::About => {
            p.circle_stroke(c, r, stroke);
            p.circle_filled(Pos2::new(c.x, c.y - r * 0.42), s * 0.075, color);
            p.line_segment(
                [
                    Pos2::new(c.x, c.y - r * 0.08),
                    Pos2::new(c.x, c.y + r * 0.48),
                ],
                stroke,
            );
        }
        IconKind::Plus => {
            p.line_segment([Pos2::new(c.x - r * 0.8, c.y), Pos2::new(c.x + r * 0.8, c.y)], stroke);
            p.line_segment([Pos2::new(c.x, c.y - r * 0.8), Pos2::new(c.x, c.y + r * 0.8)], stroke);
        }
        IconKind::Folder => {
            let pts = vec![
                Pos2::new(c.x - r, c.y - r * 0.72),
                Pos2::new(c.x - r * 0.22, c.y - r * 0.72),
                Pos2::new(c.x, c.y - r * 0.42),
                Pos2::new(c.x + r, c.y - r * 0.42),
                Pos2::new(c.x + r, c.y + r * 0.72),
                Pos2::new(c.x - r, c.y + r * 0.72),
            ];
            p.add(egui::Shape::closed_line(pts, stroke));
        }
        IconKind::Search => {
            let oc = Pos2::new(c.x - r * 0.18, c.y - r * 0.18);
            p.circle_stroke(oc, r * 0.68, stroke);
            p.line_segment(
                [
                    Pos2::new(oc.x + r * 0.48, oc.y + r * 0.48),
                    Pos2::new(c.x + r * 0.92, c.y + r * 0.92),
                ],
                stroke,
            );
        }
        IconKind::Prev => {
            let bar_x = c.x - r * 0.68;
            p.line_segment(
                [Pos2::new(bar_x, c.y - r * 0.65), Pos2::new(bar_x, c.y + r * 0.65)],
                Stroke::new((s * 0.13).clamp(1.6, 2.4), color),
            );
            let tri = vec![
                Pos2::new(c.x + r * 0.72, c.y - r * 0.65),
                Pos2::new(c.x - r * 0.40, c.y),
                Pos2::new(c.x + r * 0.72, c.y + r * 0.65),
            ];
            p.add(egui::Shape::convex_polygon(tri, color, Stroke::NONE));
        }
        IconKind::Next => {
            let bar_x = c.x + r * 0.68;
            p.line_segment(
                [Pos2::new(bar_x, c.y - r * 0.65), Pos2::new(bar_x, c.y + r * 0.65)],
                Stroke::new((s * 0.13).clamp(1.6, 2.4), color),
            );
            let tri = vec![
                Pos2::new(c.x - r * 0.72, c.y - r * 0.65),
                Pos2::new(c.x + r * 0.40, c.y),
                Pos2::new(c.x - r * 0.72, c.y + r * 0.65),
            ];
            p.add(egui::Shape::convex_polygon(tri, color, Stroke::NONE));
        }
        IconKind::Play => {
            let tri = vec![
                Pos2::new(c.x - r * 0.52, c.y - r * 0.72),
                Pos2::new(c.x + r * 0.78, c.y),
                Pos2::new(c.x - r * 0.52, c.y + r * 0.72),
            ];
            p.add(egui::Shape::convex_polygon(tri, color, Stroke::NONE));
        }
        IconKind::Pause => {
            let bw = (r * 0.48).max(2.5);
            let bh = r * 1.45;
            p.rect_filled(
                Rect::from_center_size(Pos2::new(c.x - r * 0.42, c.y), Vec2::new(bw, bh)),
                egui::CornerRadius::same(1),
                color,
            );
            p.rect_filled(
                Rect::from_center_size(Pos2::new(c.x + r * 0.42, c.y), Vec2::new(bw, bh)),
                egui::CornerRadius::same(1),
                color,
            );
        }
        IconKind::Shuffle => {
            p.line_segment(
                [
                    Pos2::new(c.x - r * 0.85, c.y - r * 0.52),
                    Pos2::new(c.x + r * 0.75, c.y + r * 0.52),
                ],
                stroke,
            );
            p.line_segment(
                [
                    Pos2::new(c.x - r * 0.85, c.y + r * 0.52),
                    Pos2::new(c.x + r * 0.75, c.y - r * 0.52),
                ],
                stroke,
            );
            // Tiny arrowheads on right
            p.line_segment(
                [
                    Pos2::new(c.x + r * 0.35, c.y - r * 0.52),
                    Pos2::new(c.x + r * 0.80, c.y - r * 0.52),
                ],
                stroke,
            );
            p.line_segment(
                [
                    Pos2::new(c.x + r * 0.80, c.y - r * 0.52),
                    Pos2::new(c.x + r * 0.80, c.y - r * 0.08),
                ],
                stroke,
            );
            p.line_segment(
                [
                    Pos2::new(c.x + r * 0.35, c.y + r * 0.52),
                    Pos2::new(c.x + r * 0.80, c.y + r * 0.52),
                ],
                stroke,
            );
            p.line_segment(
                [
                    Pos2::new(c.x + r * 0.80, c.y + r * 0.52),
                    Pos2::new(c.x + r * 0.80, c.y + r * 0.08),
                ],
                stroke,
            );
        }
        IconKind::VolumeOn | IconKind::VolumeMuted => {
            let body = vec![
                Pos2::new(c.x - r * 0.85, c.y - r * 0.34),
                Pos2::new(c.x - r * 0.36, c.y - r * 0.34),
                Pos2::new(c.x + r * 0.14, c.y - r * 0.78),
                Pos2::new(c.x + r * 0.14, c.y + r * 0.78),
                Pos2::new(c.x - r * 0.36, c.y + r * 0.34),
                Pos2::new(c.x - r * 0.85, c.y + r * 0.34),
            ];
            p.add(egui::Shape::closed_line(body, stroke));
            if kind == IconKind::VolumeOn {
                p.line_segment(
                    [
                        Pos2::new(c.x + r * 0.52, c.y - r * 0.38),
                        Pos2::new(c.x + r * 0.52, c.y + r * 0.38),
                    ],
                    stroke,
                );
                p.line_segment(
                    [
                        Pos2::new(c.x + r * 0.86, c.y - r * 0.62),
                        Pos2::new(c.x + r * 0.86, c.y + r * 0.62),
                    ],
                    stroke,
                );
            } else {
                p.line_segment(
                    [
                        Pos2::new(c.x + r * 0.42, c.y - r * 0.35),
                        Pos2::new(c.x + r * 0.94, c.y + r * 0.35),
                    ],
                    stroke,
                );
                p.line_segment(
                    [
                        Pos2::new(c.x + r * 0.94, c.y - r * 0.35),
                        Pos2::new(c.x + r * 0.42, c.y + r * 0.35),
                    ],
                    stroke,
                );
            }
        }
        IconKind::StarOutline | IconKind::StarFilled => {
            let mut pts = Vec::with_capacity(10);
            for i in 0..10 {
                let angle = -std::f32::consts::FRAC_PI_2 + (i as f32) * std::f32::consts::PI / 5.0;
                let rad = if i % 2 == 0 { r * 0.95 } else { r * 0.42 };
                pts.push(Pos2::new(c.x + rad * angle.cos(), c.y + rad * angle.sin()));
            }
            if kind == IconKind::StarFilled {
                // Draw 5 triangles from center to make clean non-convex star fill
                for i in 0..5 {
                    let prev = pts[(i * 2 + 9) % 10];
                    let tip = pts[i * 2];
                    let next = pts[i * 2 + 1];
                    p.add(egui::Shape::convex_polygon(
                        vec![c, prev, tip, next],
                        color,
                        Stroke::NONE,
                    ));
                }
            } else {
                p.add(egui::Shape::closed_line(pts, stroke));
            }
        }
        IconKind::Keycap => {
            // Crisp tactile ⌘ (command/shortcut) geometric glyph — unmistakable as "Shortcut"
            let d = r * 0.44;
            let lr = r * 0.34;
            // Central cross bars
            p.line_segment(
                [Pos2::new(c.x - d, c.y - d), Pos2::new(c.x - d, c.y + d)],
                stroke,
            );
            p.line_segment(
                [Pos2::new(c.x + d, c.y - d), Pos2::new(c.x + d, c.y + d)],
                stroke,
            );
            p.line_segment(
                [Pos2::new(c.x - d, c.y - d), Pos2::new(c.x + d, c.y - d)],
                stroke,
            );
            p.line_segment(
                [Pos2::new(c.x - d, c.y + d), Pos2::new(c.x + d, c.y + d)],
                stroke,
            );
            // 4 corner loops
            let cr = egui::CornerRadius::same(2);
            for (sx, sy) in [(-1.0_f32, -1.0_f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                let lc = Pos2::new(c.x + sx * (d + lr * 0.85), c.y + sy * (d + lr * 0.85));
                p.rect_stroke(
                    Rect::from_center_size(lc, Vec2::splat(lr * 1.7)),
                    cr,
                    stroke,
                    egui::StrokeKind::Inside,
                );
            }
        }
        IconKind::Film => {
            let frame = Rect::from_center_size(c, Vec2::new(r * 1.9, r * 1.5));
            p.rect_stroke(
                frame,
                egui::CornerRadius::same(2),
                stroke,
                egui::StrokeKind::Inside,
            );
            let tri = vec![
                Pos2::new(c.x - r * 0.22, c.y - r * 0.32),
                Pos2::new(c.x + r * 0.36, c.y),
                Pos2::new(c.x - r * 0.22, c.y + r * 0.32),
            ];
            p.add(egui::Shape::convex_polygon(tri, color, Stroke::NONE));
        }
        IconKind::Photo => {
            let frame = Rect::from_center_size(c, Vec2::new(r * 1.9, r * 1.5));
            p.rect_stroke(
                frame,
                egui::CornerRadius::same(2),
                stroke,
                egui::StrokeKind::Inside,
            );
            p.circle_filled(
                Pos2::new(c.x - r * 0.42, c.y - r * 0.26),
                s * 0.08,
                color,
            );
            let mtn = vec![
                Pos2::new(c.x - r * 0.72, c.y + r * 0.56),
                Pos2::new(c.x - r * 0.12, c.y - r * 0.05),
                Pos2::new(c.x + r * 0.22, c.y + r * 0.26),
                Pos2::new(c.x + r * 0.52, c.y - r * 0.18),
                Pos2::new(c.x + r * 0.76, c.y + r * 0.56),
            ];
            p.add(egui::Shape::line(mtn, stroke));
        }
        IconKind::Playlist => {
            for (i, w) in [(-0.55_f32, 1.0_f32), (0.0, 0.85), (0.55, 0.62)] {
                let y = c.y + i * r;
                p.line_segment(
                    [
                        Pos2::new(c.x - r * 0.85, y),
                        Pos2::new(c.x - r * 0.85 + r * 1.7 * w, y),
                    ],
                    stroke,
                );
            }
        }
        IconKind::Check => {
            p.add(egui::Shape::line(
                vec![
                    Pos2::new(c.x - r * 0.65, c.y + r * 0.05),
                    Pos2::new(c.x - r * 0.15, c.y + r * 0.56),
                    Pos2::new(c.x + r * 0.72, c.y - r * 0.54),
                ],
                stroke,
            ));
        }
        IconKind::Trash => {
            p.line_segment(
                [
                    Pos2::new(c.x - r * 0.8, c.y - r * 0.52),
                    Pos2::new(c.x + r * 0.8, c.y - r * 0.52),
                ],
                stroke,
            );
            let body = Rect::from_min_max(
                Pos2::new(c.x - r * 0.58, c.y - r * 0.45),
                Pos2::new(c.x + r * 0.58, c.y + r * 0.82),
            );
            p.rect_stroke(
                body,
                egui::CornerRadius::same(2),
                stroke,
                egui::StrokeKind::Inside,
            );
            p.line_segment(
                [
                    Pos2::new(c.x - r * 0.25, c.y - r * 0.82),
                    Pos2::new(c.x + r * 0.25, c.y - r * 0.82),
                ],
                stroke,
            );
        }
        IconKind::Edit => {
            p.line_segment(
                [
                    Pos2::new(c.x - r * 0.65, c.y + r * 0.65),
                    Pos2::new(c.x + r * 0.55, c.y - r * 0.55),
                ],
                Stroke::new((s * 0.16).clamp(2.0, 2.8), color),
            );
            p.line_segment(
                [
                    Pos2::new(c.x - r * 0.80, c.y + r * 0.80),
                    Pos2::new(c.x + r * 0.80, c.y + r * 0.80),
                ],
                stroke,
            );
        }
    }
}
