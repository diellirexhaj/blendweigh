//! Small signs, drawn with lines on a square of 16.

use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, pos2};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Ok,
    No,
    Warn,
    Find,
    Swap,
}

/// Lines: M and L with points, C with three points for a curve, O with middle and radius for a
/// circle, Z closes.
const fn path(i: Icon) -> &'static str {
    match i {
        Icon::Ok => "M3 8.5 L6.2 11.5 L13 4.5",
        Icon::No => "M4 4 L12 12 M12 4 L4 12",
        Icon::Warn => "M8 2.6 L14 13 L2 13 Z M8 6.6 L8 9.6 M8 11.2 L8 11.5",
        Icon::Find => "O7 7 4.2 M10.2 10.2 L14 14",
        Icon::Swap => "M2 5.5 L13 5.5 M10 2.5 L13 5.5 L10 8.5 M14 11 L3 11 M6 8.5 L3 11 L6 13.5",
    }
}

pub fn draw(p: &Painter, middle: Pos2, size: f32, width: f32, icon: Icon, color: Color32) {
    let k = size / 16.0;
    let at = |x: f32, y: f32| pos2(middle.x + (x - 8.0) * k, middle.y + (y - 8.0) * k);
    let stroke = Stroke::new(width * k.max(0.7), color);
    let text = path(icon);
    let mut line: Vec<Pos2> = Vec::new();
    let mut words = text.split_whitespace().peekable();
    let number = |w: Option<&str>| w.and_then(|w| w.parse::<f32>().ok()).unwrap_or(0.0);
    let flush = |line: &mut Vec<Pos2>, closed: bool| {
        if line.len() > 1 {
            let points = std::mem::take(line);
            p.add(if closed { Shape::closed_line(points, stroke) } else { Shape::line(points, stroke) });
        }
        line.clear();
    };
    while let Some(w) = words.next() {
        let (kind, first) = w.split_at(1);
        match kind {
            "M" | "L" => {
                if kind == "M" {
                    flush(&mut line, false);
                }
                let x = number(Some(first));
                line.push(at(x, number(words.next())));
            }
            "O" => {
                flush(&mut line, false);
                let x = number(Some(first));
                let y = number(words.next());
                p.circle_stroke(at(x, y), number(words.next()) * k, stroke);
            }
            "C" => {
                let mut v = [0.0; 6];
                v[0] = number(Some(first));
                for v in &mut v[1..] {
                    *v = number(words.next());
                }
                let (a, b, c, d) = (line.last().copied().unwrap_or(middle), at(v[0], v[1]), at(v[2], v[3]), at(v[4], v[5]));
                for i in 1..=8 {
                    let t = i as f32 / 8.0;
                    let s = 1.0 - t;
                    let mix = |a: f32, b: f32, c: f32, d: f32| s * s * s * a + 3.0 * s * s * t * b + 3.0 * s * t * t * c + t * t * t * d;
                    line.push(pos2(mix(a.x, b.x, c.x, d.x), mix(a.y, b.y, c.y, d.y)));
                }
            }
            _ => flush(&mut line, true),
        }
    }
    flush(&mut line, false);
}

/// The sign of the program: a treemap of three tiles, one of them much too large.
pub fn mark(p: &Painter, r: Rect) {
    let k = r.width() / 16.0;
    let tile = |x: f32, y: f32, w: f32, h: f32, c: Color32| {
        p.rect_filled(Rect::from_min_size(pos2(r.left() + x * k, r.top() + y * k), egui::vec2(w * k, h * k)), 0.0, c);
    };
    tile(0.0, 0.0, 9.6, 16.0, crate::theme::ACCENT);
    tile(10.8, 0.0, 5.2, 9.2, Color32::from_gray(228));
    tile(10.8, 10.4, 5.2, 5.6, Color32::from_gray(130));
}
