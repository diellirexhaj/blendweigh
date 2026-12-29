//! What the window shows before a file is open.

use crate::desk::Desk;
use crate::theme::*;
use crate::widgets::{button, write};
use egui::{Align, Color32, Rect, Stroke, StrokeKind, Ui, pos2, vec2};

/// A map as a sign for what the program does: x, y, width, height and colour, in parts of the whole
const PICTURE: [(f32, f32, f32, f32, u32); 10] = [
    (0.0, 0.0, 0.47, 1.0, 0),
    (0.47, 0.0, 0.33, 0.62, 1),
    (0.8, 0.0, 0.2, 0.38, 2),
    (0.8, 0.38, 0.2, 0.24, 2),
    (0.47, 0.62, 0.2, 0.38, 3),
    (0.67, 0.62, 0.15, 0.22, 4),
    (0.67, 0.84, 0.15, 0.16, 5),
    (0.82, 0.62, 0.18, 0.16, 6),
    (0.82, 0.78, 0.09, 0.22, 7),
    (0.91, 0.78, 0.09, 0.22, 7),
];

pub fn show(desk: &mut Desk, ui: &mut Ui, r: Rect) {
    let p = ui.painter();
    p.rect_filled(r, 0.0, G1);
    let c = r.center() - vec2(0.0, 24.0);
    let map = Rect::from_center_size(c - vec2(0.0, 118.0), vec2(300.0, 156.0));
    for (x, y, w, h, n) in PICTURE {
        let t = Rect::from_min_size(map.min + vec2(x * map.width(), y * map.height()), vec2(w * map.width(), h * map.height()));
        let g = blendweigh_engine::kinds::GROUPS[n as usize];
        p.rect_filled(t.shrink(1.0), 0.0, mix(G1, colour(g), 0.5));
    }
    write(p, c, Align::Center, "Why is this .blend file so big?", egui::FontId::new(22.0, medium().family), INK);
    write(p, c + vec2(0.0, 26.0), Align::Center, "Drop .blend files or a folder here. Blender is not needed, and nothing in them is changed.", text(), MID);
    let y = c.y + 62.0;
    let mut hit = None;
    let labels = ["Open files…", "Check a folder…", "Try the example"];
    let mut x = c.x - 0.5 * (3.0 * 126.0 + 2.0 * 8.0);
    for (i, l) in labels.iter().enumerate() {
        if button(ui, Rect::from_min_size(pos2(x, y - 13.0), vec2(126.0, 26.0)), l, true).clicked() {
            hit = Some(i);
        }
        x += 134.0;
    }
    match hit {
        Some(0) => desk.ask_files(),
        Some(1) => desk.ask_folder(),
        Some(_) => desk.example(),
        None => {}
    }
    ui.painter().rect_stroke(r.shrink(14.0), 0.0, Stroke::new(1.0, Color32::from_gray(0x33)), StrokeKind::Inside);
}
