//! The reports as text for a terminal.

use blendweigh_engine::advice::{self, Tip};
use blendweigh_engine::budget::Over;
use blendweigh_engine::diff::{Change, What};
use blendweigh_engine::kinds::{Group, Kind};
use blendweigh_engine::text::{change, count, many, share, size};
use blendweigh_engine::{Found, Report, State};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// Columns as wide as their longest cell. Those marked with `>` are pushed to the right.
fn table(kinds: &str, head: &[&str], rows: &[Vec<String>], indent: &str) -> String {
    let wide = |c: usize| rows.iter().map(|r| r[c].chars().count()).chain([head[c].chars().count()]).max().unwrap_or(0);
    let width: Vec<usize> = (0..head.len()).map(wide).collect();
    let mut out = String::new();
    let mut line = |cells: Vec<&str>| {
        let mut l = String::from(indent);
        for (c, (cell, side)) in cells.iter().zip(kinds.chars()).enumerate() {
            let room = " ".repeat(width[c] - cell.chars().count());
            let _ = if side == '>' { write!(l, "{room}{cell}  ") } else { write!(l, "{cell}{room}  ") };
        }
        out.push_str(l.trim_end());
        out.push('\n');
    };
    line(head.to_vec());
    rows.iter().for_each(|r| line(r.iter().map(String::as_str).collect()));
    out
}

/// What is special about an item, in few words
fn notes(r: &Report, n: usize) -> String {
    let i = &r.items[n];
    let mut v = Vec::new();
    let num = |k: &str, one: &str, more: &str| Some(i.number(k)).filter(|n| *n > 0).map(|n| many(n as usize, one, more));
    v.extend(num("vertices", "vertex", "vertices"));
    v.extend(num("shape_keys", "shape key", "shape keys"));
    v.extend(num("keyframes", "keyframe", "keyframes"));
    if i.number("width") > 0 {
        v.push(format!("{} x {}", i.number("width"), i.number("height")));
    }
    v.extend(i.packed.first().map(|p| format!("packed {}", p.media.format)));
    if let Some(l) = &i.library {
        v.push(format!("from {l}"));
    }
    if i.state != State::Used && !i.is_linked() {
        v.push(i.state.name().into());
    }
    if let Some(c) = i.copy_of {
        v.push(format!("copy of {:?}", r.items[c as usize].name));
    }
    if i.links.iter().any(|l| l.found == Found::Missing) {
        v.push("file missing".into());
    }
    v.join(", ")
}

fn wrap(text: &str, width: usize, indent: &str) -> String {
    let mut out = String::new();
    let mut used = 0;
    for w in text.split(' ') {
        let n = w.chars().count();
        if used > 0 && used + 1 + n > width {
            let _ = write!(out, "\n{indent}");
            used = 0;
        }
        if used > 0 {
            out.push(' ');
            used += 1;
        }
        out.push_str(w);
        used += n;
    }
    out
}

fn tips(all: &[Tip], out: &mut String) {
    for (n, t) in all.iter().enumerate() {
        let saves = t.saves.map_or(String::new(), |s| format!(" Up to {} less before compression.", size(s)));
        let _ = writeln!(out, "{:>3}. {}", n + 1, wrap(&format!("{}{saves}", t.what), 92, "     "));
        let _ = writeln!(out, "     {}", wrap(&t.how, 92, "     "));
    }
}

fn head(r: &Report, compressed: Option<u64>) -> String {
    let mut out = format!("{}\n", r.path.display());
    let _ = writeln!(
        out,
        "  On disk  {:>8}  {}",
        size(r.on_disk),
        if r.exact() { "not compressed".into() } else { format!("compressed with {}", r.packing.name()) }
    );
    let _ = writeln!(out, "  Inside   {:>8}  before compression. All sizes below are of this kind", size(r.inside));
    if let Some(c) = compressed {
        let _ = writeln!(out, "  Would be {:>8}  if Blender saved it with Compress on. This is measured", size(c));
    }
    let spare = r.items.iter().filter(|i| i.is_spare()).count();
    let mut v = vec![format!("Blender {}", r.version), many(r.items.len(), "item", "items")];
    if spare > 0 {
        v.push(format!("{} that no scene needs ({})", count(spare as u64), size(r.spare())));
    }
    let missing = r.missing().count();
    if missing > 0 {
        v.push(many(missing, "missing file", "missing files"));
    }
    let _ = writeln!(out, "  {}", v.join(", "));
    for p in &r.problems {
        let _ = writeln!(out, "  Careful: {}", wrap(p, 88, "           "));
    }
    out
}

pub fn report(r: &Report, list: &[usize], top: usize, whole: bool, compressed: Option<u64>) -> String {
    let mut out = head(r, compressed);
    if whole {
        let mut groups: BTreeMap<Group, (u64, usize)> = BTreeMap::new();
        for i in &r.items {
            let g = groups.entry(i.kind.group()).or_default();
            *g = (g.0 + i.bytes, g.1 + 1);
        }
        let mut groups: Vec<_> = groups.into_iter().collect();
        groups.sort_by_key(|g| std::cmp::Reverse(g.1.0));
        let rows: Vec<_> = groups.iter().map(|(g, (b, n))| vec![size(*b), share(r.share(*b)), count(*n as u64), g.name().into()]).collect();
        out.push('\n');
        out.push_str(&table(">>><", &["Size", "Share", "Items", "Group"], &rows, "  "));
    }
    let shown = &list[..top.min(list.len())];
    // Without compression the size on disk is the same number.
    let disk = !r.exact();
    let rows: Vec<_> = shown
        .iter()
        .map(|&n| {
            let i = &r.items[n];
            let mut v = vec![size(i.bytes), share(r.share(i.bytes))];
            if disk {
                v.push(format!("~{}", size(i.on_disk.round() as u64)));
            }
            v.extend([i.kind.name(), i.name.clone(), notes(r, n)]);
            v
        })
        .collect();
    out.push('\n');
    if rows.is_empty() {
        out.push_str("  Nothing fits.\n");
    } else if disk {
        out.push_str(&table(">>><<<", &["Size", "Share", "On disk", "Type", "Name", ""], &rows, "  "));
        out.push_str("  ~ is an estimate: a compressed file is compressed as a whole, not item by item.\n");
    } else {
        out.push_str(&table(">><<<", &["Size", "Share", "Type", "Name", ""], &rows, "  "));
    }
    if shown.len() < list.len() {
        let _ = writeln!(out, "  {} more, --all lists them.", count((list.len() - shown.len()) as u64));
    }
    if !whole {
        return out;
    }
    let missing: Vec<_> = r.missing().map(|(i, l)| vec![l.path.clone(), format!("{} {:?}", i.kind.name(), i.name)]).collect();
    if !missing.is_empty() {
        let _ = write!(out, "\nMissing files\n{}", table("<<", &["Path", "Asked for by"], &missing, "  "));
    }
    let all = advice::for_file(r);
    if !all.is_empty() {
        out.push_str("\nHow to make it smaller, in Blender\n");
        tips(&all[..all.len().min(6)], &mut out);
    }
    out
}

pub fn item(r: &Report, n: usize) -> String {
    let i = &r.items[n];
    let mut out = format!("{} {:?}\n", i.kind.name(), i.name);
    let _ = writeln!(out, "  Size     {:>8}  before compression, {} of the file", size(i.bytes), share(r.share(i.bytes)));
    let how = if r.exact() { "exact" } else { "an estimate" };
    let _ = writeln!(out, "  On disk  {:>8}  {how}", size(i.on_disk.round() as u64));
    if let Some(l) = &i.library {
        let _ = writeln!(out, "  Linked from {l}. Only the link is in this file");
    }
    let _ = writeln!(out, "  State: {}{}", i.state.name(), if i.fake_user && i.state != State::Kept { ", with a fake user" } else { "" });
    for (k, v) in &i.numbers {
        let _ = writeln!(out, "  {}: {}", k.replace('_', " "), count(*v));
    }
    for p in &i.packed {
        let side = p.media.size.map_or(String::new(), |(w, h)| format!(", {w} x {h} pixels"));
        let _ = writeln!(out, "  Packed {} of {}{side}", p.media.format, size(p.bytes));
    }
    for l in &i.links {
        let found = match l.found {
            Found::Yes => "found",
            Found::Missing => "missing",
            Found::Network => "on another computer, not looked for",
            Found::Unchecked => "not checked",
        };
        let _ = writeln!(out, "  File {}: {found}", l.path);
    }
    let near = |v: &[u32]| {
        let names: Vec<_> = v.iter().take(8).map(|u| format!("{} {:?}", r.items[*u as usize].kind.name(), r.items[*u as usize].name)).collect();
        let more = if v.len() > 8 { format!(" and {} more", v.len() - 8) } else { String::new() };
        if v.is_empty() { "nothing".into() } else { names.join(", ") + &more }
    };
    let _ = writeln!(out, "  Used by: {}\n  Uses: {}", near(&i.used_by), near(&i.uses));
    if !i.parts.is_empty() {
        let rows: Vec<_> =
            i.parts.iter().take(20).map(|p| vec![size(p.bytes), share(p.bytes as f64 / i.bytes.max(1) as f64), p.what.clone(), p.name.clone()]).collect();
        let _ = write!(out, "\n{}", table(">><<", &["Size", "Share", "Part", "Name"], &rows, "  "));
        if i.parts.len() > 20 {
            let _ = writeln!(out, "  {} more, --json lists them.", i.parts.len() - 20);
        }
    }
    let all = advice::for_item(r, n);
    if !all.is_empty() {
        out.push('\n');
        tips(&all, &mut out);
    }
    out
}

fn percent(a: u64, b: u64) -> String {
    if a == 0 { String::new() } else { format!("{:+.1} %", 100.0 * (b as f64 / a as f64 - 1.0)) }
}

fn what(c: &Change) -> &'static str {
    match c.what {
        What::Added => "added",
        What::Removed => "removed",
        What::Grew => "grew",
        What::Shrank => "shrank",
        What::Same => "same",
    }
}

pub fn diff(a: &Report, b: &Report, changed: &[&Change], top: usize, markdown: bool) -> String {
    let shown = &changed[..top.min(changed.len())];
    let more = changed.len() - shown.len();
    let row = |c: &&Change| {
        let most = c.most.as_ref().map_or(String::new(), |(w, x, y)| format!("{w} {}", change(*x, *y)));
        [change(c.before, c.after), what(c).into(), size(c.before), size(c.after), c.kind.name(), c.name.clone(), most].to_vec()
    };
    let rows: Vec<Vec<String>> = shown.iter().map(row).collect();
    let totals = [("On disk", a.on_disk, b.on_disk), ("Before compression", a.inside, b.inside)];
    let mut out = String::new();
    if markdown {
        // Names come from the file, so nothing in them may be read as markup.
        let safe = |t: &str| {
            t.chars().flat_map(|c| ['\\'].into_iter().filter(move |_| c.is_ascii_punctuation() && !".,:-+%".contains(c)).chain([c])).collect::<String>()
        };
        let _ = writeln!(out, "| | Before | After | Change |\n|---|--:|--:|--:|");
        for (t, x, y) in totals {
            let _ = writeln!(out, "| **{t}** | {} | {} | {} {} |", size(x), size(y), change(x, y), percent(x, y));
        }
        if !rows.is_empty() {
            let _ = writeln!(out, "\n| Change | | Before | After | Type | Name | Mostly |\n|--:|---|--:|--:|---|---|---|");
            for r in &rows {
                let _ = writeln!(out, "| {} |", r.iter().map(|c| safe(c)).collect::<Vec<_>>().join(" | "));
            }
            out.push_str("\nSizes of items are before compression.\n");
        }
    } else {
        let _ = writeln!(out, "{} -> {}", a.path.display(), b.path.display());
        for (t, x, y) in totals {
            let _ = writeln!(out, "  {t:<18}  {:>8} -> {:>8}  {:>9}  {}", size(x), size(y), change(x, y), percent(x, y));
        }
        for p in a.problems.iter().chain(&b.problems) {
            let _ = writeln!(out, "  Careful: {}", wrap(p, 88, "           "));
        }
        out.push('\n');
        if rows.is_empty() {
            out.push_str("  Every item has the same size.\n");
        } else {
            out.push_str(&table("><>><<<", &["Change", "", "Before", "After", "Type", "Name", "Mostly"], &rows, "  "));
        }
    }
    if more > 0 {
        let _ = writeln!(out, "{}{} more, --all lists them.", if markdown { "\n" } else { "  " }, count(more as u64));
    }
    out
}

fn inside(p: &Path, folder: &Path) -> String {
    p.strip_prefix(folder).unwrap_or(p).display().to_string()
}

pub fn folder(path: &Path, all: &[(PathBuf, Result<Report, String>)], backups: &[(PathBuf, u64)]) -> String {
    let mut good: Vec<&Report> = all.iter().filter_map(|(_, r)| r.as_ref().ok()).collect();
    good.sort_by_key(|r| std::cmp::Reverse(r.on_disk));
    let mut out = format!("{}\n  {}, {} on disk\n", path.display(), many(all.len(), ".blend file", ".blend files"), size(good.iter().map(|r| r.on_disk).sum()));
    if !backups.is_empty() {
        let bytes = backups.iter().map(|b| b.1).sum();
        let _ = writeln!(out, "  {} of earlier versions (.blend1 and so on) take another {}", many(backups.len(), "backup", "backups"), size(bytes));
    }
    let row = |r: &&Report| {
        let i = r.by_size().into_iter().map(|i| &r.items[i]).find(|i| i.kind != Kind::File);
        let largest = i.map_or(String::new(), |i| format!("{} {:?}, {} of it", i.kind.name(), i.name, share(r.share(i.bytes))));
        let missing = Some(r.missing().count()).filter(|n| *n > 0).map_or(String::new(), |n| count(n as u64));
        let file = inside(&r.path, path) + if r.problems.is_empty() { "" } else { " (damaged)" };
        vec![size(r.on_disk), size(r.inside), size(r.spare()), missing, file, largest]
    };
    if !good.is_empty() {
        let rows: Vec<_> = good.iter().map(row).collect();
        out.push('\n');
        out.push_str(&table(">>>><<", &["On disk", "Inside", "Unused", "Missing", "File", "Largest item"], &rows, "  "));
    }
    let missing: Vec<_> =
        good.iter().flat_map(|r| r.missing().map(|(i, l)| vec![l.path.clone(), inside(&r.path, path), format!("{} {:?}", i.kind.name(), i.name)])).collect();
    if !missing.is_empty() {
        let _ = write!(out, "\nMissing files\n{}", table("<<<", &["Path", "In", "Asked for by"], &missing, "  "));
    }
    let bad: Vec<_> = all.iter().filter_map(|(p, r)| r.as_ref().err().map(|e| vec![inside(p, path), e.clone()])).collect();
    if !bad.is_empty() {
        let _ = write!(out, "\nCould not be read\n{}", table("<<", &["File", "Why"], &bad, "  "));
    }
    out
}

pub type Checked = [(PathBuf, Result<(Report, Vec<Over>), String>)];

pub fn check(all: &Checked) -> String {
    let mut out = String::new();
    for (p, r) in all {
        match r {
            Ok((r, over)) if over.is_empty() => {
                let _ = writeln!(out, "ok    {}  {}", p.display(), size(r.on_disk));
            }
            Ok((_, over)) => {
                let _ = writeln!(out, "over  {}", p.display());
                for o in over {
                    let _ = writeln!(out, "        {}", o.say());
                }
            }
            Err(e) => {
                let _ = writeln!(out, "error {}\n        {e}", p.display());
            }
        }
    }
    let over = all.iter().filter(|(_, r)| r.as_ref().is_ok_and(|r| !r.1.is_empty())).count();
    let _ = writeln!(out, "\n{} checked, {} over budget", many(all.len(), "file", "files"), over);
    out
}

fn escape(s: &str, property: bool) -> String {
    let mut s = s.replace('%', "%25").replace('\r', "%0D").replace('\n', "%0A");
    if property {
        s = s.replace(':', "%3A").replace(',', "%2C");
    }
    s
}

pub fn github(all: &Checked) -> String {
    let mut out = String::new();
    for (p, r) in all {
        let path = escape(&p.display().to_string().replace('\\', "/"), true);
        let mut note = |title: &str, text: &str| {
            let _ = writeln!(out, "::error file={path},title={}::{}", escape(title, true), escape(text, false));
        };
        match r {
            Ok((_, over)) => over.iter().for_each(|o| note(&format!("blendweigh {}", o.limit), &o.say())),
            Err(e) => note("blendweigh", e),
        }
    }
    out
}
