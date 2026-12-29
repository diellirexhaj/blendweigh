//! One file: numbers at the top, groups on the left, map and list in the middle, details on the right.

use crate::desk::{By, Desk, Only, Ready, empty};
use crate::icons::{self, Icon};
use crate::list::{Entry, number, table, words};
use crate::theme::*;
use crate::widgets::{button, dock, fitted, galley, gap, head, note_in, strip, write};
use crate::{details, tiles};
use blendweigh_engine::kinds::GROUPS;
use blendweigh_engine::text::{count, many, share, size};
use blendweigh_engine::{Found, Report, State};
use egui::{Align, Color32, Id, Rect, Role, ScrollArea, Sense, Stroke, Ui, WidgetInfo, pos2, vec2};
use std::sync::Arc;

/// What is special about an item, in few words
pub fn notes(r: &Report, n: usize) -> String {
    let i = &r.items[n];
    let mut v = Vec::new();
    for (k, one, more) in [
        ("vertices", "vertex", "vertices"),
        ("shape_keys", "shape key", "shape keys"),
        ("keyframes", "keyframe", "keyframes"),
        ("points", "point", "points"),
        ("nodes", "node", "nodes"),
        ("bones", "bone", "bones"),
    ] {
        if i.number(k) > 0 {
            v.push(many(i.number(k) as usize, one, more));
        }
    }
    if i.number("width") > 0 {
        v.push(format!("{} x {}", i.number("width"), i.number("height")));
    }
    v.extend(i.packed.first().map(|p| format!("packed {}", p.media.format)));
    if let Some(l) = &i.library {
        v.push(format!("from {l}"));
    }
    if let Some(c) = i.copy_of {
        v.push(format!("copy of {}", r.items[c as usize].name));
    }
    v.join(", ")
}

/// The state of an item for the list, with a colour if it needs attention
pub fn state(r: &Report, n: usize) -> (String, Color32) {
    let i = &r.items[n];
    if i.links.iter().any(|l| l.found == Found::Missing) {
        return ("file missing".into(), BAD);
    }
    match i.state {
        _ if i.is_linked() => ("linked".into(), LOW),
        State::Used if i.copy_of.is_some() => ("copy".into(), WARN),
        State::Used => ("used".into(), LOW),
        State::Asset => ("asset".into(), LOW),
        s => (s.name().into(), WARN),
    }
}

pub fn show(desk: &mut Desk, ui: &mut Ui, r: Rect) {
    let Some(d) = desk.current() else { return };
    let ready = match &d.state {
        None => {
            write(ui.painter(), r.center(), Align::Center, &format!("Reading {}…", d.name()), text(), MID);
            return;
        }
        Some(Err(e)) => {
            let (e, name) = (e.clone(), d.name());
            icons::draw(ui.painter(), r.center() - vec2(0.0, 40.0), 26.0, 1.6, Icon::Warn, WARN);
            write(ui.painter(), r.center() - vec2(0.0, 12.0), Align::Center, &format!("{name} could not be read"), medium(), INK);
            write(ui.painter(), r.center() + vec2(0.0, 8.0), Align::Center, &e, text(), MID);
            return;
        }
        Some(Ok(r)) => r.clone(),
    };
    let mut top = Rect::from_min_size(r.min, vec2(r.width(), 46.0));
    facts(desk, ui, top, &ready);
    if !ready.report.problems.is_empty() {
        let b = Rect::from_min_size(pos2(r.left(), top.bottom() + 1.0), vec2(r.width(), 22.0));
        ui.painter().rect_filled(b, 0.0, mix(G1, WARN, 0.18));
        icons::draw(ui.painter(), pos2(b.left() + 15.0, b.center().y), 11.0, 1.8, Icon::Warn, WARN);
        let words = fitted(ui.painter(), &ready.report.problems.join("  "), text(), b.width() - 40.0);
        write(ui.painter(), pos2(b.left() + 27.0, b.center().y), Align::Min, &words, text(), INK);
        top.max.y = b.bottom();
    }
    let body = Rect::from_min_max(pos2(r.left(), top.bottom() + 1.0), r.max);
    let left = Rect::from_min_size(body.min, vec2(238.0, body.height()));
    let right = Rect::from_min_max(pos2(body.right() - 336.0, body.top()), body.max);
    let middle = Rect::from_min_max(pos2(left.right() + 1.0, body.top()), pos2(right.left() - 1.0, body.bottom()));
    // The border between the map and the list can be moved.
    let id = Id::unique("map share");
    let mut part = ui.data_mut(|d| d.get_persisted::<f32>(id)).unwrap_or(0.56);
    let y = middle.top() + middle.height() * part;
    let grip = Rect::from_min_max(pos2(middle.left(), y - 2.0), pos2(middle.right(), y + 3.0));
    let g = ui.interact(grip, id, Sense::drag()).on_hover_cursor(egui::CursorIcon::ResizeVertical);
    if g.dragged() {
        part = (part + g.drag_delta().y / middle.height()).clamp(0.15, 0.85);
        ui.data_mut(|d| d.insert_persisted(id, part));
    }

    dock(ui, left, "groups", |ui| groups(desk, ui, &ready));
    let map = Rect::from_min_max(middle.min, pos2(middle.right(), y - 1.0));
    dock(ui, map, "map", |ui| tiles::show(desk, ui, map, &ready));
    let below = Rect::from_min_max(pos2(middle.left(), y + 1.0), middle.max);
    dock(ui, below, "list", |ui| list(desk, ui, &ready));
    dock(ui, right, "details", |ui| details::show(desk, ui, &ready));
    if g.hovered() || g.dragged() {
        ui.painter().hline(middle.x_range(), y, Stroke::new(2.0, ACCENT));
    }
}

fn facts(desk: &mut Desk, ui: &mut Ui, r: Rect, ready: &Arc<Ready>) {
    let measured = desk.current().and_then(|d| d.measured);
    let path = desk.current().is_some_and(|d| matches!(d.input, blendweigh_engine::Input::Path(_)));
    let q = &ready.report;
    ui.painter().rect_filled(r, 0.0, G1);
    let packing = if q.exact() { "not compressed".into() } else { format!("compressed, {}", q.packing.name()) };
    let ratio = if q.exact() { String::new() } else { format!("{:.1} times as much", q.inside as f64 / q.on_disk.max(1) as f64) };
    let cells = [
        ("Size on disk", size(q.on_disk), packing, INK),
        ("Before compression", size(q.inside), ratio, INK),
        ("Not needed by a scene", size(ready.spare.0), many(ready.spare.1, "item", "items"), if ready.spare.0 > 0 { WARN } else { INK }),
        ("Packed files", size(ready.packed.0), many(ready.packed.1, "item", "items"), INK),
        ("Missing files", count(ready.missing as u64), String::new(), if ready.missing > 0 { BAD } else { INK }),
        ("Saved with", format!("Blender {}", q.version), String::new(), INK),
    ];
    let mut x = r.left() + 12.0;
    for (n, (title, v, more, ink)) in cells.iter().enumerate() {
        let p = ui.painter();
        let a = write(p, pos2(x, r.top() + 13.0), Align::Min, title, text(), LOW);
        let b = write(p, pos2(x, r.top() + 31.0), Align::Min, v, big(), *ink);
        let c = if more.is_empty() { 0.0 } else { write(p, pos2(x + b + 7.0, r.top() + 32.0), Align::Min, more, text(), MID) + 7.0 };
        x += a.max(b + c) + 18.0;
        // What does not fit any more is left out, not cut through.
        if cells.get(n + 1).is_some_and(|next| x + 18.0 + galley(p, next.0, text(), LOW).size().x.max(galley(p, &next.1, big(), INK).size().x) > r.right()) {
            break;
        }
        if n + 1 < cells.len() {
            p.vline(x, r.top() + 9.0..=r.bottom() - 9.0, Stroke::new(1.0, LINE));
        }
        x += 18.0;
    }
    if !q.exact() || !path {
        return;
    }
    if let Some(m) = measured {
        let p = ui.painter();
        write(p, pos2(r.right() - 12.0, r.top() + 31.0), Align::Max, &size(m), big(), ACCENT);
        write(p, pos2(r.right() - 12.0, r.top() + 13.0), Align::Max, "Compressed it would be", text(), LOW);
    } else if desk.resting() {
        let label = "Measure with compression";
        let w = galley(ui.painter(), label, text(), INK).size().x + 18.0;
        let b = Rect::from_min_size(pos2(r.right() - w - 8.0, r.center().y - 10.0), vec2(w, 20.0));
        if x < b.left() && button(ui, b, label, true).on_hover_text("How large the file would be if Blender saved it with Compress on").clicked() {
            desk.measure();
        }
    }
}

/// A row that can be switched on, with a size and a bar for its share
fn row(ui: &mut Ui, name: &str, square: Option<Color32>, n: usize, bytes: u64, part: f64, on: bool) -> bool {
    let (r, a) = strip(ui, 30.0, Sense::click());
    a.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, on, name));
    let p = ui.painter();
    if on || a.hovered() {
        p.rect_filled(r, 0.0, if on { CHOSEN } else { HOVER });
    }
    if a.has_focus() {
        p.rect_stroke(r, 0.0, Stroke::new(1.0, ACCENT), egui::StrokeKind::Inside);
    }
    let y = r.top() + 11.0;
    let mut x = r.left() + 9.0;
    if let Some(c) = square {
        p.rect_filled(Rect::from_center_size(pos2(x + 4.0, y), vec2(8.0, 8.0)), 0.0, c);
    }
    x += 15.0;
    let ink = if on {
        ON_CHOSEN
    } else if n == 0 {
        LOW
    } else {
        INK
    };
    let w = write(p, pos2(r.right() - 9.0, y), Align::Max, &size(bytes), mono(), ink);
    let name = fitted(p, name, text(), r.right() - 14.0 - w - x);
    let used = write(p, pos2(x, y), Align::Min, &name, text(), ink);
    let number = count(n as u64);
    if r.right() - 20.0 - w - x - used > 8.0 * number.len() as f32 {
        write(p, pos2(x + used + 6.0, y), Align::Min, &number, mono(), LOW);
    }
    let track = Rect::from_min_max(pos2(x, r.bottom() - 8.0), pos2(r.right() - 9.0, r.bottom() - 5.0));
    p.rect_filled(track, 0.0, G3);
    if part > 0.0 {
        let w = (track.width() * part as f32).max(1.0);
        p.rect_filled(Rect::from_min_size(track.min, vec2(w, track.height())), 0.0, square.unwrap_or(MID));
    }
    a.on_hover_text(format!("{} of everything before compression", share(part))).clicked()
}

fn groups(desk: &mut Desk, ui: &mut Ui, ready: &Ready) {
    let q = &ready.report;
    let Some(d) = desk.current() else { return };
    ScrollArea::vertical().id_salt("groups").auto_shrink([false, false]).show(ui, |ui| {
        head(ui, "What is in the file", "");
        if row(ui, "Everything", None, q.items.len(), q.inside, 1.0, !d.is_sifted()) {
            d.show_all();
        }
        let mut order: Vec<usize> = (0..GROUPS.len()).filter(|g| ready.groups[*g].1 > 0).collect();
        order.sort_by_key(|g| std::cmp::Reverse(ready.groups[*g].0));
        for g in order {
            let (bytes, n) = ready.groups[g];
            let on = d.group == Some(GROUPS[g]);
            if row(ui, GROUPS[g].name(), Some(colour(GROUPS[g])), n, bytes, q.share(bytes), on) {
                d.group = (!on).then_some(GROUPS[g]);
                d.sift();
            }
        }
        gap(ui, 6.0);
        head(ui, "Show only", "");
        let missing: Vec<u64> = (0..q.items.len()).filter(|i| Only::Missing.fits(q, *i)).map(|i| q.items[i].bytes).collect();
        for (o, (bytes, n)) in
            [(Only::Spare, ready.spare), (Only::Packed, ready.packed), (Only::Copies, ready.copies), (Only::Missing, (missing.iter().sum(), missing.len()))]
        {
            let on = d.only.as_ref() == Some(&o);
            if row(ui, o.name(), None, n, bytes, q.share(bytes), on) && (n > 0 || on) {
                d.only = (!on).then_some(o);
                d.sift();
            }
        }
        if let Some(t) = &d.preview {
            gap(ui, 6.0);
            head(ui, "Preview in the file", "");
            let (r, _) = strip(ui, 150.0, Sense::hover());
            let s = t.size_vec2();
            let k = (r.width() - 18.0).min(134.0) / s.x.max(s.y);
            let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            ui.painter().image(t.id(), Rect::from_center_size(r.center(), s * k), whole, Color32::WHITE);
        }
    });
}

fn list(desk: &mut Desk, ui: &mut Ui, ready: &Ready) {
    let q = &ready.report;
    let Some(d) = desk.current() else { return };
    let h = head(ui, "Items", "");
    let field = Rect::from_min_max(pos2(h.right() - 240.0, h.top() + 1.0), pos2(h.right() - 1.0, h.bottom() - 1.0));
    if search(ui, field, &mut d.search) {
        d.sift();
    }
    if d.is_sifted() {
        let b = Rect::from_min_size(pos2(field.left() - 66.0, h.top() + 1.0), vec2(62.0, h.height() - 2.0));
        if button(ui, b, "Show all", true).clicked() {
            d.show_all();
        }
    }
    if d.shown.is_empty() {
        return empty(ui, "Nothing fits.");
    }
    let exact = q.exact();
    let disk = if exact { "On disk" } else { "~ On disk" };
    let cols = [
        words("Type", 112.0),
        words("Name", 0.0),
        number("Size", 76.0),
        number("Share", 116.0).spare(2),
        number(disk, 80.0).spare(1),
        words("What is in it", 0.0).spare(3),
        words("State", 98.0),
    ];
    const BY: [(By, usize); 3] = [(By::Type, 0), (By::Name, 1), (By::Size, 2)];
    let sorted = BY.iter().find(|b| b.0 == d.sort.0).map(|b| (b.1, d.sort.1));
    let largest = d.shown.iter().map(|i| q.items[*i].bytes).max().unwrap_or(1).max(1) as f32;
    let shown = &d.shown;
    let chosen = d.chosen.and_then(|c| shown.iter().position(|i| *i == c));
    // Every file keeps its own place in the list.
    let hits = table(ui, &format!("items {}", d.id), &cols, shown.len(), sorted, &[0, 1, 2], chosen, |row, col| {
        let n = shown[row];
        let i = &q.items[n];
        let c = colour(i.kind.group());
        match col {
            0 => Entry::new(i.kind.name()).square(c),
            1 => Entry::new(&i.name),
            2 => Entry::new(size(i.bytes)),
            3 => Entry::low(share(q.share(i.bytes))).bar(i.bytes as f32 / largest, mix(G1, c, 0.8)),
            4 => Entry::low(size(i.on_disk.round() as u64)),
            5 => Entry::low(notes(q, n)),
            _ => {
                let (t, ink) = state(q, n);
                Entry::new(t).ink(ink)
            }
        }
    });
    if let Some(i) = hits.double {
        d.chosen = Some(d.shown[i]);
        d.inside = d.chosen;
    } else if let Some(i) = hits.row {
        d.chosen = Some(d.shown[i]);
    }
    if let Some(c) = hits.head {
        let by = BY[c].0;
        d.sort = (by, d.sort.0 == by && !d.sort.1);
        let inside = d.inside;
        d.sift();
        d.inside = inside;
    }
}

/// A field for a word to look for. True when it changed.
pub fn search(ui: &mut Ui, r: Rect, words: &mut String) -> bool {
    ui.painter().rect_filled(r, 0.0, G0);
    icons::draw(ui.painter(), pos2(r.left() + 11.0, r.center().y), 11.0, 1.8, Icon::Find, LOW);
    let inner = Rect::from_min_max(pos2(r.left() + 21.0, r.top()), pos2(r.right() - 4.0, r.bottom()));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::left_to_right(Align::Center)));
    let field = egui::TextEdit::singleline(words)
        .id(Id::unique("search"))
        .frame(egui::Frame::NONE)
        .margin(egui::Margin::ZERO)
        .hint_text(egui::RichText::new("Search by name or type").color(LOW))
        .align(egui::Align2::LEFT_CENTER)
        .desired_width(inner.width());
    let a = child.add_sized(inner.size(), field);
    a.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, "Search by name or type"));
    if a.has_focus() {
        ui.painter().rect_stroke(r, 0.0, Stroke::new(1.0, ACCENT), egui::StrokeKind::Inside);
    }
    a.changed()
}

pub fn warn(ui: &mut Ui, words: &str) {
    note_in(ui, words, WARN);
}
