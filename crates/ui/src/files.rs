//! All .blend files of a folder, and the files they ask for that are not there.

use crate::desk::{Desk, empty};
use crate::list::{Entry, number, table, words};
use crate::theme::*;
use crate::widgets::{button, dock, fitted, gap, head, note, pair, strip, wide_button, write};
use crate::work::Folder;
use blendweigh_engine::Report;
use blendweigh_engine::kinds::Kind;
use blendweigh_engine::text::{count, many, share, size};
use egui::{Align, Rect, ScrollArea, Sense, Ui, pos2, vec2};
use std::path::Path;

/// Places in `files`, the largest on disk first and those that could not be read at the end
pub fn rows(f: &Folder) -> Vec<usize> {
    let mut v: Vec<usize> = (0..f.files.len()).collect();
    v.sort_by_key(|i| std::cmp::Reverse(f.files[*i].1.as_ref().map_or(0, |r| r.on_disk)));
    v
}

fn inside(p: &Path, folder: &Path) -> String {
    p.strip_prefix(folder).unwrap_or(p).display().to_string()
}

fn largest(r: &Report) -> Option<usize> {
    r.by_size().into_iter().find(|i| r.items[*i].kind != Kind::File)
}

pub fn show(desk: &mut Desk, ui: &mut Ui, r: Rect) {
    let Some(f) = &desk.folder else {
        if !desk.resting() {
            write(ui.painter(), r.center(), Align::Center, "Reading the files…", text(), MID);
            return;
        }
        write(ui.painter(), r.center() - vec2(0.0, 26.0), Align::Center, "Check all .blend files of a folder", medium(), INK);
        write(ui.painter(), r.center() - vec2(0.0, 6.0), Align::Center, "Sizes, the largest item of each file, and linked files that are missing", text(), MID);
        if button(ui, Rect::from_center_size(r.center() + vec2(0.0, 22.0), vec2(110.0, 24.0)), "Open folder…", true).clicked() {
            desk.ask_folder();
        }
        return;
    };
    let good: Vec<&Report> = f.files.iter().filter_map(|x| x.1.as_ref().ok()).collect();
    let missing: usize = good.iter().map(|r| r.missing().count()).sum();
    let backups: u64 = f.backups.iter().map(|b| b.1).sum();
    let top = Rect::from_min_size(r.min, vec2(r.width(), 46.0));
    ui.painter().rect_filled(top, 0.0, G1);
    let mut x = top.left() + 12.0;
    for (title, v, more, ink) in [
        (".blend files", count(f.files.len() as u64), String::new(), INK),
        ("On disk together", size(good.iter().map(|r| r.on_disk).sum()), String::new(), INK),
        ("Not needed by a scene", size(good.iter().map(|r| r.spare()).sum()), "before compression".into(), INK),
        ("Missing files", count(missing as u64), String::new(), if missing > 0 { BAD } else { INK }),
        ("Backups like .blend1", size(backups), many(f.backups.len(), "file", "files"), INK),
    ] {
        let p = ui.painter();
        let a = write(p, pos2(x, top.top() + 13.0), Align::Min, title, text(), LOW);
        let b = write(p, pos2(x, top.top() + 31.0), Align::Min, &v, big(), ink);
        let c = if more.is_empty() { 0.0 } else { 7.0 + write(p, pos2(x + b + 7.0, top.top() + 32.0), Align::Min, &more, text(), MID) };
        x += a.max(b + c) + 36.0;
    }
    let body = Rect::from_min_max(pos2(r.left(), top.bottom() + 1.0), r.max);
    let right = Rect::from_min_max(pos2(body.right() - 336.0, body.top()), body.max);
    let left = Rect::from_min_max(body.min, pos2(right.left() - 1.0, body.bottom()));
    let rows = rows(f);
    let most = good.iter().map(|r| r.on_disk).max().unwrap_or(1).max(1) as f32;
    let hits = dock(ui, left, "files", |ui| {
        head(ui, "Files", &f.path.display().to_string());
        if rows.is_empty() {
            empty(ui, "There are no .blend files in this folder.");
            return Default::default();
        }
        let cols = [
            words("File", 0.0),
            number("On disk", 140.0),
            number("Inside", 84.0).spare(2),
            number("Not needed", 84.0).spare(2),
            number("Missing", 66.0),
            words("Largest item", 0.0),
            words("Blender", 62.0).spare(3),
        ];
        table(ui, "files", &cols, rows.len(), None, &[], desk.folder_row, |row, col| {
            let (p, r) = &f.files[rows[row]];
            match (col, r) {
                (0, Ok(r)) => Entry::new(inside(p, &f.path)).ink(if r.problems.is_empty() { INK } else { WARN }),
                (0, Err(_)) => Entry::new(inside(p, &f.path)).ink(BAD),
                (5, Err(e)) => Entry::new(e).ink(BAD),
                (1, Ok(r)) => Entry::new(size(r.on_disk)).bar(r.on_disk as f32 / most, MID),
                (2, Ok(r)) => Entry::low(size(r.inside)),
                (3, Ok(r)) => Entry::low(size(r.spare())),
                (4, Ok(r)) => match r.missing().count() {
                    0 => Entry::low("0"),
                    n => Entry::new(count(n as u64)).ink(BAD),
                },
                (5, Ok(r)) => largest(r).map_or(Entry::default(), |i| {
                    let i = &r.items[i];
                    Entry::new(format!("{}  {} of it", i.name, share(r.share(i.bytes)))).square(colour(i.kind.group()))
                }),
                (6, Ok(r)) => Entry::low(&r.version),
                _ => Entry::default(),
            }
        })
    });
    let chosen = desk.folder_row.and_then(|r| rows.get(r)).map(|n| &f.files[*n]);
    let open = dock(ui, right, "file", |ui| {
        let title = if chosen.is_some() { "This file" } else { "Missing files" };
        head(ui, title, "");
        let mut open = false;
        ScrollArea::vertical().id_salt(("file", desk.folder_row)).auto_shrink([false, false]).show(ui, |ui| {
            if let Some((p, r)) = chosen {
                note(ui, &inside(p, &f.path));
                match r {
                    Err(e) => crate::contents::warn(ui, e),
                    Ok(r) => {
                        pair(ui, "On disk", &size(r.on_disk), "");
                        pair(ui, "Before compression", &size(r.inside), "");
                        r.problems.iter().for_each(|p| crate::contents::warn(ui, p));
                        gap(ui, 6.0);
                        let (b, _) = strip(ui, 24.0, Sense::hover());
                        open = wide_button(ui, Rect::from_min_max(pos2(b.left() + 9.0, b.top()), pos2(b.right() - 9.0, b.bottom())), "Show its contents")
                            .clicked();
                        gap(ui, 8.0);
                        head(ui, "Largest items", "");
                        for n in r.by_size().into_iter().take(8) {
                            pair(ui, &format!("{}  {}", r.items[n].kind.name(), r.items[n].name), &size(r.items[n].bytes), "");
                        }
                    }
                }
            }
            let shown: Vec<_> = match chosen {
                Some((p, Ok(r))) => vec![(p, r)],
                Some(_) => vec![],
                None => f.files.iter().filter_map(|(p, r)| r.as_ref().ok().map(|r| (p, r))).collect(),
            };
            let all: Vec<_> = shown.iter().flat_map(|(p, r)| r.missing().map(move |(i, l)| (*p, i, l))).collect();
            if chosen.is_some() && !all.is_empty() {
                head(ui, "Missing files", &count(all.len() as u64));
            }
            if chosen.is_none() && all.is_empty() {
                note(ui, "All linked files were found. Choose a row to see more about a file.");
            }
            for (p, i, l) in all.iter().take(300) {
                let (r, a) = strip(ui, 34.0, Sense::hover());
                let paint = ui.painter();
                write(paint, pos2(r.left() + 9.0, r.top() + 11.0), Align::Min, &fitted(paint, &l.path, text(), r.width() - 18.0), text(), BAD);
                let mut by = format!("for {} {}", i.kind.name(), i.name);
                if chosen.is_none() {
                    by += &format!(" in {}", inside(p, &f.path));
                }
                write(paint, pos2(r.left() + 9.0, r.top() + 25.0), Align::Min, &fitted(paint, &by, text(), r.width() - 18.0), text(), LOW);
                a.on_hover_text(&l.path);
            }
            if all.len() > 300 {
                note(ui, &format!("and {} more", count(all.len() as u64 - 300)));
            }
        });
        open
    });
    if let Some(i) = hits.row {
        desk.folder_row = Some(i);
    }
    if let Some(i) = hits.double {
        desk.folder_row = Some(i);
        desk.open_row();
    } else if open {
        desk.open_row();
    }
}
