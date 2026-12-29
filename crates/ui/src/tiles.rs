//! The map: every item is a tile, and its area is its size.

use crate::desk::{Desk, Doc, Ready};
use crate::theme::*;
use crate::widgets::{fitted, galley, named, write};
use blendweigh_engine::kinds::{GROUPS, Group};
use blendweigh_engine::map::{Tile, layout};
use blendweigh_engine::text::{count, share, size};
use egui::{Align, Color32, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

/// What a click on a tile does
#[derive(Clone, Copy, PartialEq)]
enum To {
    Item(usize),
    Group(Group),
    Part(usize),
    /// So many small ones of a group that they share a tile
    Rest(Option<Group>, usize, u64),
}

/// Tiles below this many square points are put together.
const LEAST: f64 = 60.0;

struct Place {
    rect: Rect,
    to: To,
}

fn tile(r: Rect) -> Tile {
    Tile { x: r.left(), y: r.top(), w: r.width(), h: r.height() }
}

fn rect(t: &Tile) -> Rect {
    Rect::from_min_size(pos2(t.x, t.y), vec2(t.w, t.h))
}

/// Lays out things with their sizes, largest first. The smallest are put together.
fn spread(all: &[(u64, usize)], into: Rect, group: Option<Group>, make: impl Fn(usize) -> To, out: &mut Vec<Place>) {
    let sum: u64 = all.iter().map(|a| a.0).sum();
    if sum == 0 || into.width() < 2.0 || into.height() < 2.0 {
        return;
    }
    let point = into.width() as f64 * into.height() as f64 / sum as f64;
    let mut n = all.partition_point(|a| a.0 as f64 * point >= LEAST);
    if all.len() - n == 1 {
        n += 1;
    }
    let mut v: Vec<(u64, To)> = all[..n].iter().map(|a| (a.0, make(a.1))).collect();
    if n < all.len() {
        let rest = all[n..].iter().map(|a| a.0).sum();
        let at = v.partition_point(|x| x.0 >= rest);
        v.insert(at, (rest, To::Rest(group, all.len() - n, rest)));
    }
    let sizes: Vec<f64> = v.iter().map(|x| x.0 as f64).collect();
    out.extend(layout(&sizes, tile(into)).iter().zip(&v).map(|(t, x)| Place { rect: rect(t), to: x.1 }));
}

/// The way from the whole file to what is shown, each step can be clicked. Gives the room below.
fn path(ui: &mut Ui, r: Rect, d: &mut Doc, ready: &Ready) -> Rect {
    let head = Rect::from_min_size(r.min, vec2(r.width(), 24.0));
    ui.painter().rect_filled(head, 0.0, G2);
    let mut steps: Vec<String> = vec!["Everything".into()];
    steps.extend(d.group.map(|g| g.name().to_string()));
    if let Some(o) = &d.only {
        steps.push(o.name().trim_end_matches('.').into());
    }
    if !d.search.trim().is_empty() {
        steps.push(format!("“{}”", d.search.trim()));
    }
    steps.extend(d.inside.map(|i| ready.report.items[i].name.clone()));
    let shown: u64 = match d.inside {
        Some(i) => ready.report.items[i].bytes,
        None => d.shown.iter().map(|i| ready.report.items[*i].bytes).sum(),
    };
    let total = format!("{}  {}", size(shown), share(ready.report.share(shown)));
    let right = head.right() - 9.0 - write(ui.painter(), pos2(head.right() - 9.0, head.center().y), Align::Max, &total, mono(), MID);
    let (mut x, mut go) = (head.left() + 9.0, None);
    for (i, s) in steps.iter().enumerate() {
        let last = i + 1 == steps.len();
        if i > 0 {
            x += write(ui.painter(), pos2(x + 6.0, head.center().y), Align::Min, "›", text(), LOW) + 12.0;
        }
        let s = fitted(ui.painter(), s, medium(), (right - x - 20.0).clamp(10.0, 300.0));
        let w = galley(ui.painter(), &s, medium(), INK).size().x;
        let b = Rect::from_min_size(pos2(x - 4.0, head.top() + 2.0), vec2(w + 8.0, 20.0));
        let mut ink = if last { INK } else { MID };
        if !last {
            let a = ui.interact(b, ui.scope_id().with(("path", i)), Sense::click());
            named(&a, &format!("Back to {s}"));
            if a.hovered() || a.has_focus() {
                ink = ACCENT;
            }
            if a.clicked() {
                go = Some(i);
            }
        }
        write(ui.painter(), pos2(x, head.center().y), Align::Min, &s, medium(), ink);
        x += w;
    }
    match go {
        Some(0) => d.show_all(),
        Some(_) => d.inside = None,
        None => {}
    }
    Rect::from_min_max(pos2(r.left(), head.bottom() + 1.0), r.max)
}

pub fn show(desk: &mut Desk, ui: &mut Ui, r: Rect, ready: &Ready) {
    let Some(d) = desk.current() else { return };
    let r = path(ui, r, d, ready);
    let items = &ready.report.items;
    let mut heads = Vec::new();
    let mut all = Vec::new();
    let bytes = |v: &[usize]| v.iter().map(|i| (items[*i].bytes, *i)).collect::<Vec<_>>();
    if let Some(i) = d.inside {
        let parts: Vec<(u64, usize)> = items[i].parts.iter().enumerate().map(|(n, p)| (p.bytes, n)).collect();
        spread(&parts, r, None, To::Part, &mut all);
    } else {
        // The list may be sorted in another way.
        let mut shown = d.shown.clone();
        shown.sort_by_key(|i| std::cmp::Reverse(items[*i].bytes));
        let mut groups: Vec<(Group, Vec<usize>, u64)> = GROUPS.iter().map(|g| (*g, Vec::new(), 0)).collect();
        for i in shown {
            let g = &mut groups[GROUPS.iter().position(|g| *g == items[i].kind.group()).unwrap_or(7)];
            g.1.push(i);
            g.2 += items[i].bytes;
        }
        groups.retain(|g| g.2 > 0);
        groups.sort_by_key(|g| std::cmp::Reverse(g.2));
        if groups.len() == 1 {
            spread(&bytes(&groups[0].1), r, Some(groups[0].0), To::Item, &mut all);
        } else {
            let sizes: Vec<f64> = groups.iter().map(|g| g.2 as f64).collect();
            for (t, g) in layout(&sizes, tile(r)).iter().zip(&groups) {
                let mut inner = rect(t).shrink(1.0);
                if inner.width() > 46.0 && inner.height() > 40.0 {
                    let h = Rect::from_min_size(inner.min, vec2(inner.width(), 18.0));
                    heads.push((h, g.0, g.2));
                    inner.min.y += 19.0;
                }
                spread(&bytes(&g.1), inner, Some(g.0), To::Item, &mut all);
            }
        }
    }

    let a = ui.interact(r, ui.scope_id().with("map"), Sense::click());
    // For screen readers a picture: what it does needs a place to click on, and the list can do the same.
    a.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, "Map of the file. The list below shows the same"));
    let mouse = a.hover_pos();
    let p = ui.painter().with_clip_rect(r);
    p.rect_filled(r, 0.0, G0);
    let mut under = None;
    for (h, g, b) in &heads {
        let on = mouse.is_some_and(|m| h.contains(m));
        if on {
            under = Some(To::Group(*g));
        }
        p.rect_filled(*h, 0.0, if on { G4 } else { G2 });
        p.rect_filled(Rect::from_center_size(pos2(h.left() + 9.0, h.center().y), vec2(8.0, 8.0)), 0.0, colour(*g));
        let number = size(*b);
        let room = h.width() - 24.0;
        let w = galley(&p, &number, mono(), LOW).size().x;
        let words = fitted(&p, g.name(), medium(), room);
        let used = write(&p, pos2(h.left() + 18.0, h.center().y), Align::Min, &words, medium(), INK);
        if room - used > w + 12.0 {
            write(&p, pos2(h.right() - 6.0, h.center().y), Align::Max, &number, mono(), MID);
        }
    }
    let one = d.inside.map(|i| items[i].kind.group());
    for t in &all {
        let r = t.rect.shrink(0.5);
        let on = mouse.is_some_and(|m| t.rect.contains(m));
        if on {
            under = Some(t.to);
        }
        let (group, name, more, bytes) = match t.to {
            To::Item(i) => (items[i].kind.group(), items[i].name.clone(), items[i].kind.name(), items[i].bytes),
            To::Part(n) => {
                let part = &items[d.inside.unwrap_or(0)].parts[n];
                let (a, b) = if part.name.is_empty() { (&part.what, &part.name) } else { (&part.name, &part.what) };
                (one.unwrap_or(Group::Rest), a.clone(), b.clone(), part.bytes)
            }
            To::Rest(g, n, b) => (g.or(one).unwrap_or(Group::Rest), format!("{} smaller", count(n as u64)), String::new(), b),
            To::Group(g) => (g, String::new(), String::new(), 0),
        };
        let rest = matches!(t.to, To::Rest(..));
        let c = colour(group);
        let fill = mix(G1, c, if rest { 0.18 } else { 0.44 } + if on { 0.18 } else { 0.0 });
        p.rect_filled(r, 0.0, fill);
        if r.width() > 34.0 && r.height() > 15.0 {
            let q = p.with_clip_rect(r.shrink(1.0));
            let lines = [(name, text(), INK), (size(bytes), mono(), mix(INK, fill, 0.18)), (more, text(), mix(INK, fill, 0.3))];
            // One line stands in the middle of a low tile.
            let mut y = if r.height() < 32.0 { r.center().y } else { r.top() + 11.0 };
            for (s, font, ink) in lines {
                if y + 7.0 > r.bottom() && y != r.center().y {
                    break;
                }
                let s = fitted(&q, &s, font.clone(), r.width() - 9.0);
                if s != "…" {
                    write(&q, pos2(r.left() + 5.0, y), Align::Min, &s, font, ink);
                }
                y += 15.0;
            }
        }
    }
    if let Some(t) = all.iter().find(|t| matches!(t.to, To::Item(i) if Some(i) == d.chosen)) {
        p.rect_stroke(t.rect.shrink(0.5), 0.0, Stroke::new(2.0, Color32::WHITE), StrokeKind::Inside);
    }

    let Some(to) = under else { return };
    if a.double_clicked() || a.triple_clicked() {
        if let To::Item(i) = to {
            d.inside = Some(i);
            d.chosen = Some(i);
        }
    } else if a.clicked() {
        match to {
            To::Item(i) => d.chosen = Some(i),
            To::Group(g) | To::Rest(Some(g), ..) if d.group != Some(g) => {
                d.group = Some(g);
                d.sift();
            }
            _ => {}
        }
    }
    let r = &ready.report;
    let lines: Vec<(String, Color32)> = match to {
        To::Item(i) => {
            let item = &r.items[i];
            let mut v =
                vec![(format!("{}  {}", item.kind.name(), item.name), INK), (format!("{}, {} of the file", size(item.bytes), share(r.share(item.bytes))), MID)];
            let more = crate::contents::notes(r, i);
            if !more.is_empty() {
                v.push((more, MID));
            }
            v.push(("Double-click to look inside".into(), LOW));
            v
        }
        To::Part(n) => {
            let item = &r.items[d.inside.unwrap_or(0)];
            let part = &item.parts[n];
            let of = part.bytes as f64 / item.bytes.max(1) as f64;
            vec![(format!("{}  {}", part.what, part.name), INK), (format!("{}, {} of {}", size(part.bytes), share(of), item.name), MID)]
        }
        To::Group(g) => {
            let (b, n) = ready.groups[GROUPS.iter().position(|x| *x == g).unwrap_or(7)];
            vec![(g.name().into(), INK), (format!("{}, {} items", size(b), count(n as u64)), MID), ("Click to see only these".into(), LOW)]
        }
        To::Rest(_, n, b) => vec![(format!("{} smaller ones", count(n as u64)), INK), (format!("{} together", size(b)), MID)],
    };
    a.on_hover_ui_at_pointer(|ui| {
        egui::Frame::new().inner_margin(egui::Margin::symmetric(8, 5)).show(ui, |ui| {
            ui.set_max_width(420.0);
            for (l, ink) in lines {
                ui.label(egui::RichText::new(l).color(ink));
            }
        });
    });
}
