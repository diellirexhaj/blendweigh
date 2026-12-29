//! Two versions side by side.

use crate::contents::search;
use crate::desk::{Compared, Desk, empty};
use crate::icons::Icon;
use crate::list::{Entry, number, table, words};
use crate::theme::*;
use crate::widgets::{button, dock, gap, head, icon_button, note, pair, pair_in, strip, switch, switch_width, write};
use blendweigh_engine::diff::{Change, What};
use blendweigh_engine::text::{change, count, size};
use egui::{Align, Color32, Rect, ScrollArea, Sense, Ui, pos2, vec2};
use std::collections::BTreeMap;

const KINDS: [(Option<What>, &str); 5] =
    [(None, "All"), (Some(What::Added), "Added"), (Some(What::Removed), "Removed"), (Some(What::Grew), "Grew"), (Some(What::Shrank), "Shrank")];

fn word(w: What) -> &'static str {
    match w {
        What::Added => "added",
        What::Removed => "removed",
        What::Grew => "grew",
        What::Shrank => "shrank",
        What::Same => "same",
    }
}

fn ink(a: u64, b: u64) -> Color32 {
    match a.cmp(&b) {
        std::cmp::Ordering::Less => mix(MORE, INK, 0.25),
        std::cmp::Ordering::Equal => MID,
        std::cmp::Ordering::Greater => mix(LESS, INK, 0.35),
    }
}

/// The changes that are shown, by their place in `all`
pub fn rows(c: &Compared) -> Vec<usize> {
    let words = c.search.trim().to_lowercase();
    let fits = |x: &Change| {
        x.what != What::Same
            && c.what.is_none_or(|w| w == x.what)
            && (words.is_empty() || x.name.to_lowercase().contains(&words) || x.kind.name().to_lowercase().contains(&words))
    };
    c.all.iter().enumerate().filter(|(_, x)| fits(x)).map(|(i, _)| i).collect()
}

fn percent(a: u64, b: u64) -> String {
    if a == 0 { String::new() } else { format!("{:+.1} %", 100.0 * (b as f64 / a as f64 - 1.0)) }
}

pub fn show(desk: &mut Desk, ui: &mut Ui, r: Rect) {
    let open: Vec<(u64, String)> = desk.docs.iter().filter(|d| d.ready().is_some()).map(|d| (d.id, d.name())).collect();
    if open.len() < 2 {
        let p = ui.painter();
        write(p, r.center() - vec2(0.0, 26.0), Align::Center, "Two files are needed to compare", medium(), INK);
        let words = if open.is_empty() { "Open an older and a newer version of a file." } else { "Open another version of the file." };
        write(p, r.center() - vec2(0.0, 6.0), Align::Center, words, text(), MID);
        if button(ui, Rect::from_center_size(r.center() + vec2(0.0, 22.0), vec2(110.0, 24.0)), "Open files…", true).clicked() {
            desk.ask_files();
        }
        return;
    }
    let top = Rect::from_min_size(r.min, vec2(r.width(), 34.0));
    ui.painter().rect_filled(top, 0.0, G1);
    let mut ids = desk.compared.ids;
    let y = top.center().y;
    let mut x = top.left() + 12.0;
    for (n, title) in ["Before", "After"].into_iter().enumerate() {
        x += write(ui.painter(), pos2(x, y), Align::Min, title, text(), LOW) + 8.0;
        let b = Rect::from_min_size(pos2(x, y - 10.0), vec2(270.0, 20.0));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(b).layout(egui::Layout::left_to_right(Align::Center)));
        let name = open.iter().find(|o| o.0 == ids[n]).map_or("Choose a file", |o| &o.1);
        let shown = crate::widgets::fitted(ui.painter(), name, text(), 230.0);
        let a = egui::ComboBox::from_id_salt(("version", n)).width(262.0).selected_text(shown).show_ui(&mut child, |ui| {
            for (id, name) in &open {
                ui.selectable_value(&mut ids[n], *id, name);
            }
        });
        a.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, format!("{title}: {name}")));
        x += 280.0;
        if n == 0 {
            if icon_button(ui, Rect::from_min_size(pos2(x, y - 10.0), vec2(26.0, 20.0)), Icon::Swap, "Swap before and after").clicked() {
                ids.swap(0, 1);
            }
            x += 40.0;
        }
    }
    if ids != desk.compared.ids {
        desk.compare(ids);
    }
    let get = |id| desk.docs.iter().find(|d| d.id == id).and_then(|d| d.ready());
    let (Some(a), Some(b)) = (get(ids[0]), get(ids[1])) else { return };
    let (a, b) = (&a.report, &b.report);

    let facts = Rect::from_min_size(pos2(r.left(), top.bottom() + 1.0), vec2(r.width(), 46.0));
    ui.painter().rect_filled(facts, 0.0, G1);
    let mut x = facts.left() + 12.0;
    for (title, m, n) in [("Size on disk", a.on_disk, b.on_disk), ("Before compression", a.inside, b.inside), ("Not needed by a scene", a.spare(), b.spare())] {
        let p = ui.painter();
        write(p, pos2(x, facts.top() + 13.0), Align::Min, title, text(), LOW);
        let y = facts.top() + 31.0;
        let mut w = write(p, pos2(x, y), Align::Min, &change(m, n), big(), ink(m, n)) + 9.0;
        w += write(p, pos2(x + w, y), Align::Min, &format!("{} to {}  {}", size(m), size(n), percent(m, n)), text(), MID);
        x += w.max(130.0) + 36.0;
    }

    let body = Rect::from_min_max(pos2(r.left(), facts.bottom() + 1.0), r.max);
    let right = Rect::from_min_max(pos2(body.right() - 336.0, body.top()), body.max);
    let left = Rect::from_min_max(body.min, pos2(right.left() - 1.0, body.bottom()));
    let c = &mut desk.compared;
    dock(ui, left, "changes", |ui| {
        let (h, _) = strip(ui, 26.0, Sense::hover());
        ui.painter().rect_filled(h, 0.0, G2);
        let names: Vec<String> = KINDS
            .iter()
            .map(|(k, n)| {
                let m = c.all.iter().filter(|x| x.what != What::Same && k.is_none_or(|k| k == x.what)).count();
                format!("{n} {}", count(m as u64))
            })
            .collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let on = KINDS.iter().position(|k| k.0 == c.what);
        if let Some(i) = switch(ui, "Changes", pos2(h.left() + 8.0, h.center().y), None, &names, on) {
            (c.what, c.chosen) = (KINDS[i].0, None);
        }
        let from = h.left() + 24.0 + switch_width(ui, &names);
        let field = Rect::from_min_max(pos2(from.max(h.right() - 240.0), h.top() + 3.0), pos2(h.right() - 3.0, h.bottom() - 3.0));
        if search(ui, field, &mut c.search) {
            c.chosen = None;
        }
        let rows = rows(c);
        if rows.is_empty() {
            let same = c.all.iter().all(|x| x.what == What::Same);
            return empty(ui, if same { "Every item has the same size in both files." } else { "Nothing fits." });
        }
        let cols = [
            number("Change", 92.0),
            words("", 30.0),
            words("Type", 122.0),
            words("Name", 0.0),
            words("", 76.0),
            number("Before", 84.0).spare(2),
            number("After", 84.0).spare(2),
            words("Mostly", 0.0).spare(1),
        ];
        let all = &c.all;
        let chosen = c.chosen.and_then(|n| rows.iter().position(|r| *r == n));
        let hits = table(ui, "changes", &cols, rows.len(), None, &[], chosen, |row, col| {
            let x = &all[rows[row]];
            let none = |v: u64, w: What| if x.what == w { Entry::low("–") } else { Entry::low(size(v)) };
            match col {
                0 => Entry::new(change(x.before, x.after)).ink(ink(x.before, x.after)),
                2 => Entry::new(x.kind.name()).square(colour(x.kind.group())),
                3 => Entry::new(&x.name),
                4 => Entry::new(word(x.what)).ink(MID),
                5 => none(x.before, What::Added),
                6 => none(x.after, What::Removed),
                7 => x.most.as_ref().map_or(Entry::default(), |(w, a, b)| Entry::low(format!("{w} {}", change(*a, *b)))),
                _ => Entry::default(),
            }
        });
        if let Some(i) = hits.row.or(hits.double) {
            c.chosen = Some(rows[i]);
        }
    });

    dock(ui, right, "change", |ui| {
        head(ui, "What changed in it", "");
        let Some(x) = c.chosen.and_then(|n| c.all.get(n)) else {
            note(
                ui,
                "Choose a row to see which parts of it changed. Items belong together when they have the same type and name, so a new name shows as one removed and one added.",
            );
            return;
        };
        ScrollArea::vertical().id_salt("change parts").auto_shrink([false, false]).show(ui, |ui| {
            let (r, _) = strip(ui, 44.0, Sense::hover());
            let p = ui.painter();
            p.rect_filled(Rect::from_min_size(pos2(r.left() + 9.0, r.top() + 9.0), vec2(3.0, 28.0)), 0.0, colour(x.kind.group()));
            let name = crate::widgets::fitted(p, &x.name, big(), r.width() - 30.0);
            write(p, pos2(r.left() + 20.0, r.top() + 15.0), Align::Min, &name, big(), INK);
            write(p, pos2(r.left() + 20.0, r.top() + 32.0), Align::Min, &format!("{}, {}", x.kind.name(), word(x.what)), text(), MID);
            pair(ui, "Before", &size(x.before), "");
            pair(ui, "After", &size(x.after), "");
            pair_in(ui, "Change", &change(x.before, x.after), "", ink(x.before, x.after));
            let mut parts: BTreeMap<(&str, &str), [u64; 2]> = BTreeMap::new();
            let mut numbers: BTreeMap<&str, [u64; 2]> = BTreeMap::new();
            for (side, (r, n)) in [(a, x.items[0]), (b, x.items[1])].into_iter().enumerate() {
                let Some(i) = n.map(|n| &r.items[n]) else { continue };
                i.parts.iter().for_each(|p| parts.entry((&p.what, &p.name)).or_default()[side] += p.bytes);
                i.numbers.iter().for_each(|(k, v)| numbers.entry(k).or_default()[side] = *v);
            }
            if x.items.iter().all(Option::is_some) && numbers.values().any(|v| v[0] != v[1]) {
                head(ui, "In numbers", "");
                for (k, [m, n]) in numbers.iter().filter(|(_, v)| v[0] != v[1]) {
                    let k = k.replace('_', " ");
                    pair(ui, &format!("{}{}", k[..1].to_uppercase(), &k[1..]), &format!("{} to {}", count(*m), count(*n)), "");
                }
            }
            let mut parts: Vec<_> = parts.into_iter().filter(|(_, v)| v[0] != v[1]).collect();
            parts.sort_by_key(|(_, v)| std::cmp::Reverse(v[0].abs_diff(v[1])));
            if !parts.is_empty() {
                gap(ui, 4.0);
                head(ui, "Parts", "");
                for ((what, name), [m, n]) in parts.iter().take(40) {
                    let words = if name.is_empty() { what.to_string() } else { format!("{what}: {name}") };
                    pair_in(ui, &words, &change(*m, *n), "", ink(*m, *n));
                }
            }
        });
    });
}
