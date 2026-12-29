//! The right column: what can be done to make the file smaller, or everything about one item.

use crate::desk::{Desk, Only, Picture, Ready};
use crate::theme::*;
use crate::widgets::{fitted, gap, head, head_button, named, note, note_in, pair, pair_in, strip, wide_button, write};
use blendweigh_engine::advice::{self, Tip};
use blendweigh_engine::text::{count, many, share, size};
use blendweigh_engine::{Found, Item, Linked, State};
use egui::{Align, Rect, ScrollArea, Sense, Stroke, Ui, pos2, vec2};

pub fn show(desk: &mut Desk, ui: &mut Ui, ready: &Ready) {
    let chosen = desk.current().and_then(|d| d.chosen);
    let title = if chosen.is_some() { "Details" } else { "How to make it smaller" };
    let h = head(ui, title, "");
    if chosen.is_some()
        && head_button(ui, h, "Tips for the file")
        && let Some(d) = desk.current()
    {
        d.chosen = None;
    }
    ScrollArea::vertical().id_salt(("details", chosen)).auto_shrink([false, false]).show(ui, |ui| match chosen {
        Some(n) => item(desk, ui, ready, n),
        None => file(desk, ui, ready),
    });
}

fn tip(ui: &mut Ui, t: &Tip) {
    note_in(ui, &t.what, INK);
    if let Some(s) = t.saves {
        note_in(ui, &format!("Up to {} less, before compression", size(s)), ACCENT);
    }
    note(ui, &t.how);
}

fn file(desk: &mut Desk, ui: &mut Ui, ready: &Ready) {
    let q = &ready.report;
    if ready.tips.is_empty() {
        note(ui, "There is nothing that stands out. The largest items are in the list, and each has its own details.");
    }
    let mut show = None;
    for t in &ready.tips {
        tip(ui, t);
        if !t.items.is_empty() {
            let (r, _) = strip(ui, 20.0, Sense::hover());
            let label = if t.items.len() == 1 { format!("Show {}", q.items[t.items[0]].name) } else { format!("Show these {}", count(t.items.len() as u64)) };
            let r = Rect::from_min_max(pos2(r.left() + 9.0, r.top()), pos2(r.right() - 9.0, r.bottom()));
            let label = fitted(ui.painter(), &label, text(), r.width() - 18.0);
            if wide_button(ui, r, &label).clicked() {
                show = Some(t);
            }
        }
        gap(ui, 9.0);
        let r = ui.cursor();
        ui.painter().hline(r.left()..=r.left() + ui.available_width(), r.top() - 1.0, Stroke::new(1.0, LINE));
        gap(ui, 3.0);
    }
    if let (Some(t), Some(d)) = (show, desk.current()) {
        d.show_all();
        if let [one] = t.items[..] {
            d.choose(one);
        } else {
            d.only = Some(Only::These(t.items.clone(), t.what.clone()));
        }
    }
    let missing: Vec<_> = q.missing().map(|(i, l)| (l.path.clone(), format!("{} {}", i.kind.name(), i.name))).collect();
    if !missing.is_empty() {
        head(ui, "Missing files", &count(missing.len() as u64));
        for (p, by) in missing.iter().take(200) {
            let (r, a) = strip(ui, 34.0, Sense::hover());
            let paint = ui.painter();
            let shown = fitted(paint, p, text(), r.width() - 18.0);
            write(paint, pos2(r.left() + 9.0, r.top() + 11.0), Align::Min, &shown, text(), BAD);
            let by = fitted(paint, &format!("for {by}"), text(), r.width() - 18.0);
            write(paint, pos2(r.left() + 9.0, r.top() + 25.0), Align::Min, &by, text(), LOW);
            a.on_hover_text(p);
        }
        if missing.len() > 200 {
            note(ui, &format!("and {} more", count(missing.len() as u64 - 200)));
        }
        note(ui, "File > External Data > Find Missing Files looks for them in a folder.");
    }
}

fn status(i: &Item) -> String {
    match i.state {
        State::Used if i.kind == blendweigh_engine::kinds::Kind::File => "Part of every .blend file".into(),
        State::Used => "Needed by a scene".into(),
        State::Window => "Only open in an editor".into(),
        State::Asset => "Kept as an asset".into(),
        State::Kept => "No scene needs it, a fake user keeps it".into(),
        State::Unused => "Nothing needs it".into(),
    }
}

/// Names of other items that can be clicked
fn near(ui: &mut Ui, ready: &Ready, title: &str, all: &[u32]) -> Option<usize> {
    let mut go = None;
    if all.is_empty() {
        return None;
    }
    head(ui, title, &count(all.len() as u64));
    for (row, n) in all.iter().take(50).enumerate() {
        let i = &ready.report.items[*n as usize];
        let (r, a) = strip(ui, ROW, Sense::click());
        named(&a, &format!("Go to {} {}", i.kind.name(), i.name));
        let p = ui.painter();
        if a.hovered() || a.has_focus() {
            p.rect_filled(r, 0.0, HOVER);
        }
        p.rect_filled(Rect::from_center_size(pos2(r.left() + 13.0, r.center().y), vec2(8.0, 8.0)), 0.0, colour(i.kind.group()));
        let w = write(p, pos2(r.right() - 9.0, r.center().y), Align::Max, &size(i.bytes), mono(), LOW);
        let kind = write(p, pos2(r.left() + 24.0, r.center().y), Align::Min, &i.kind.name(), text(), LOW);
        let x = r.left() + 30.0 + kind;
        let name = fitted(p, &i.name, text(), r.right() - 16.0 - w - x);
        write(p, pos2(x, r.center().y), Align::Min, &name, text(), INK);
        if a.clicked() {
            go = Some(all[row] as usize);
        }
    }
    if all.len() > 50 {
        note(ui, &format!("and {} more", count(all.len() as u64 - 50)));
    }
    go
}

fn item(desk: &mut Desk, ui: &mut Ui, ready: &Ready, n: usize) {
    desk.want_picture(n);
    let q = &ready.report;
    let i = &q.items[n];
    let c = colour(i.kind.group());
    let (r, _) = strip(ui, 44.0, Sense::hover());
    let p = ui.painter();
    p.rect_filled(Rect::from_min_size(pos2(r.left() + 9.0, r.top() + 9.0), vec2(3.0, 28.0)), 0.0, c);
    let name = fitted(p, &i.name, big(), r.width() - 30.0);
    write(p, pos2(r.left() + 20.0, r.top() + 15.0), Align::Min, &name, big(), INK);
    write(p, pos2(r.left() + 20.0, r.top() + 32.0), Align::Min, &i.kind.name(), text(), MID);
    if name != i.name {
        note(ui, &i.name);
    }
    pair(ui, "Size before compression", &size(i.bytes), "");
    pair(ui, "Share of the file", &share(q.share(i.bytes)), "");
    pair(ui, if q.exact() { "On disk" } else { "On disk, an estimate" }, &size(i.on_disk.round() as u64), "");
    if let Some(l) = &i.library {
        note(ui, &format!("Linked from {l}. Only the link is in this file."));
    } else {
        let ink = if matches!(i.state, State::Kept | State::Unused) { WARN } else { MID };
        note_in(ui, &status(i), ink);
    }
    if !i.numbers.is_empty() {
        head(ui, "In numbers", "");
        for (k, v) in &i.numbers {
            let k = k.replace('_', " ");
            pair(ui, &format!("{}{}", k[..1].to_uppercase(), &k[1..]), &count(*v), "");
        }
    }
    for f in &i.packed {
        head(ui, "Packed file", f.media.format);
        pair(ui, "Size", &size(f.bytes), "");
        if let Some((w, h)) = f.media.size {
            pair(ui, "Pixels", &format!("{} x {}", count(w as u64), count(h as u64)), "");
        }
    }
    if let Some(d) = desk.current()
        && let Some((_, p)) = d.picture.as_ref().filter(|p| p.0 == n)
    {
        match p {
            Picture::Asked => note(ui, "Unpacking the picture…"),
            Picture::Not(e) => note(ui, &format!("The picture cannot be shown: {e}")),
            Picture::There(t) => {
                let s = t.size_vec2();
                let k = ((ui.available_width() - 18.0) / s.x).min(230.0 / s.y).min(4.0);
                let (r, _) = strip(ui, s.y * k + 12.0, Sense::hover());
                let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                let r = Rect::from_center_size(r.center(), s * k);
                ui.painter().rect_filled(r, 0.0, G3);
                ui.painter().image(t.id(), r, whole, egui::Color32::WHITE);
            }
        }
    }
    for l in &i.links {
        let what = match l.what {
            Linked::File => "Linked file",
            Linked::Sequence => "Row of files",
            Linked::Tiles => "Tiles of a picture",
            Linked::Folder => "Linked folder",
        };
        let (word, ink) = match l.found {
            Found::Yes => ("found", MID),
            Found::Missing => ("missing", BAD),
            Found::Network => ("on another computer, not looked for", MID),
            Found::Unchecked => ("not looked for", MID),
        };
        head(ui, what, "");
        note(ui, &l.path);
        pair_in(ui, "On this computer", word, "", ink);
    }
    let tips = advice::for_item(q, n);
    if !tips.is_empty() {
        head(ui, "How to make it smaller", "");
        for t in &tips {
            tip(ui, t);
            gap(ui, 4.0);
        }
    }
    if i.parts.len() > 1 {
        let h = head(ui, "What it is made of", "");
        if head_button(ui, h, "Show on the map")
            && let Some(d) = desk.current()
        {
            d.inside = Some(n);
        }
        for part in i.parts.iter().take(30) {
            let (r, a) = strip(ui, 26.0, Sense::hover());
            let p = ui.painter();
            let y = r.top() + 10.0;
            let w = write(p, pos2(r.right() - 9.0, y), Align::Max, &size(part.bytes), mono(), INK);
            let words = if part.name.is_empty() { part.what.clone() } else { format!("{}: {}", part.what, part.name) };
            let shown = fitted(p, &words, text(), r.width() - w - 28.0);
            write(p, pos2(r.left() + 9.0, y), Align::Min, &shown, text(), MID);
            let track = Rect::from_min_max(pos2(r.left() + 9.0, r.bottom() - 6.0), pos2(r.right() - 9.0, r.bottom() - 3.0));
            p.rect_filled(track, 0.0, G3);
            let k = part.bytes as f32 / i.bytes.max(1) as f32;
            p.rect_filled(Rect::from_min_size(track.min, vec2((track.width() * k).max(1.0), 3.0)), 0.0, mix(G1, c, 0.8));
            a.on_hover_text(format!("{words}, {}", many(part.blocks as usize, "block", "blocks")));
        }
        if i.parts.len() > 30 {
            note(ui, &format!("and {} more", count(i.parts.len() as u64 - 30)));
        }
    }
    let go = near(ui, ready, "Used by", &i.used_by).or(near(ui, ready, "Uses", &i.uses));
    if let (Some(g), Some(d)) = (go, desk.current()) {
        d.choose(g);
    }
}
