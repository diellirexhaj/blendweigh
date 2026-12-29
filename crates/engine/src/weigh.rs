//! Reads a file twice: first the headers of all blocks and the list of data types, then everything
//! with names, contents and connections. Every byte of the file ends up in exactly one item.

use crate::blocks::{Block, Header, Next};
use crate::dna::{Dna, Pointer, Struct, clean, until_zero};
use crate::kinds::Kind;
use crate::media::{self, Media};
use crate::parts::{Label, Rules};
use crate::source::{Input, Packing, Source, Watch, place};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use xxhash_rust::xxh3::Xxh3;

/// Who needs an item
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    /// A scene needs it, directly or through others
    Used,
    /// Only a window shows it
    Window,
    /// Nothing needs it. It is marked as an asset, or an asset needs it.
    Asset,
    /// Nothing needs it. A fake user keeps it, or something with a fake user needs it.
    Kept,
    /// Nothing needs it, and Blender will drop it
    Unused,
}

impl State {
    pub fn name(self) -> &'static str {
        match self {
            State::Used => "used",
            State::Window => "only in a window",
            State::Asset => "asset",
            State::Kept => "fake user only",
            State::Unused => "unused",
        }
    }
}

/// Bytes of one sort within an item
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Part {
    pub what: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub name: String,
    pub bytes: u64,
    pub blocks: u64,
}

/// Data that is in an item twice
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Repeat {
    pub what: String,
    pub name: String,
    /// The name of the first one
    pub of: String,
    pub bytes: u64,
}

/// A picture, sound or font in the file
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Packed {
    #[serde(flatten)]
    pub media: Media,
    /// Where it is in the unpacked bytes
    #[serde(skip)]
    pub at: u64,
    pub bytes: u64,
}

/// A file that the .blend file points to
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Link {
    /// As it stands in the file. `//` is the folder of the .blend file.
    pub path: String,
    pub what: Linked,
    pub found: Found,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Linked {
    File,
    /// One of a row of files with a number in the name
    Sequence,
    /// One of the tiles of a large picture
    Tiles,
    Folder,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Found {
    Unchecked,
    Yes,
    Missing,
    /// On another computer. It is not looked for, because asking for it would sign in there.
    Network,
}

#[derive(Clone, Debug)]
pub struct Item {
    pub kind: Kind,
    pub name: String,
    /// The library it comes from, if only the link is in this file
    pub library: Option<String>,
    /// With the headers of its blocks
    pub bytes: u64,
    pub blocks: u64,
    /// Exact without compression, otherwise an estimate
    pub on_disk: f64,
    pub state: State,
    pub fake_user: bool,
    pub asset: bool,
    pub uses: Vec<u32>,
    pub used_by: Vec<u32>,
    /// Largest first
    pub parts: Vec<Part>,
    /// Vertices, keyframes and so on
    pub numbers: BTreeMap<&'static str, u64>,
    pub packed: Vec<Packed>,
    pub links: Vec<Link>,
    /// Another item with the same large data
    pub copy_of: Option<u32>,
    pub repeats: Vec<Repeat>,
    /// Large blocks, by their contents
    hashes: Vec<(u128, u64)>,
}

impl Item {
    pub fn is_linked(&self) -> bool {
        self.library.is_some()
    }

    /// Whether it could go without a change in any scene
    pub fn is_spare(&self) -> bool {
        matches!(self.state, State::Kept | State::Unused) && !self.is_linked()
    }

    pub fn number(&self, what: &str) -> u64 {
        self.numbers.get(what).copied().unwrap_or(0)
    }
}

/// The small picture of the file, red, green, blue and opacity, from the top
#[derive(Clone, Debug)]
pub struct Preview {
    pub size: [u32; 2],
    pub rgba: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct Report {
    pub path: PathBuf,
    /// Size on disk
    pub on_disk: u64,
    /// Size of everything before compression. The items add up to this.
    pub inside: u64,
    pub packing: Packing,
    /// Like 5.2
    pub version: String,
    pub items: Vec<Item>,
    pub preview: Option<Preview>,
    /// What went wrong. The numbers are still those of the part that could be read.
    pub problems: Vec<String>,
}

impl Report {
    /// Whether sizes on disk per item are exact
    pub fn exact(&self) -> bool {
        self.packing == Packing::None
    }

    pub fn share(&self, bytes: u64) -> f64 {
        if self.inside == 0 { 0.0 } else { bytes as f64 / self.inside as f64 }
    }

    /// Numbers of the items, largest first
    pub fn by_size(&self) -> Vec<usize> {
        let mut v: Vec<usize> = (0..self.items.len()).collect();
        v.sort_by(|a, b| self.items[*b].bytes.cmp(&self.items[*a].bytes).then_with(|| self.items[*a].name.cmp(&self.items[*b].name)));
        v
    }

    pub fn spare(&self) -> u64 {
        self.items.iter().filter(|i| i.is_spare()).map(|i| i.bytes).sum()
    }

    pub fn missing(&self) -> impl Iterator<Item = (&Item, &Link)> {
        self.items.iter().flat_map(|i| i.links.iter().map(move |l| (i, l))).filter(|(_, l)| l.found == Found::Missing)
    }
}

/// Large enough to look for copies of it
const LARGE: u64 = 4 << 10;
/// Kept of a packed file, for its kind and size
const HEAD: u64 = 256 << 10;
/// Bytes without a type may be a list of pointers up to this size
const LIST: u64 = 1 << 20;
/// Structs with pointers are looked into up to this size per block and per item
const LOOK_BLOCK: u64 = 256 << 20;
const LOOK_ITEM: usize = 512 << 20;
/// Blocks of one item that are told apart
const MOST_BLOCKS: usize = 16_000_000;
const MOST_ITEMS: usize = 4_000_000;
const MOST_DNA: u64 = 64 << 20;
/// Parts of one item that are told apart in the result
const MOST_PARTS: usize = 200;

/// An item after the first pass
struct Raw {
    kind: Kind,
    name: String,
    old: u64,
    start: u64,
    bytes: u64,
    blocks: u64,
    linked: bool,
}

struct First {
    header: Header,
    raw: Vec<Raw>,
    dna: Option<Vec<u8>>,
    inside: u64,
    problems: Vec<String>,
}

fn file_part(code: &str) -> String {
    match code {
        "TEST" => "Preview of the file".into(),
        "DNA1" => "List of data types".into(),
        "GLOB" => "Settings of the file".into(),
        "REND" => "Frame range".into(),
        "USER" => "Preferences".into(),
        "ENDB" => "End mark".into(),
        other => format!("Block {}", clean(other)),
    }
}

fn first(s: &mut Source) -> Result<First, String> {
    let header = Header::read(s)?;
    let file = |name: &str, start, bytes, blocks| Raw { kind: Kind::File, name: name.into(), old: 0, start, bytes, blocks, linked: false };
    let mut out = First { header, raw: vec![file("First line", 0, header.size, 0)], dna: None, inside: 0, problems: Vec::new() };
    let mut buf = Vec::new();
    let mut over = false;
    while !over {
        let start = s.pos();
        let b = match header.next(s, &mut buf) {
            Ok(Next::Block(b)) => b,
            Ok(Next::End) => {
                out.problems.push("The file ends too early. It was probably not copied or saved completely.".into());
                let bytes = s.pos() - start;
                if bytes > 0 {
                    out.raw.push(file("Cut off", start, bytes, 0));
                }
                break;
            }
            Ok(Next::Broken) => {
                out.problems.push(format!("The file is damaged at byte {start}. What comes after that could not be read."));
                s.skip(u64::MAX >> 1)?;
                out.raw.push(file("Damaged", start, s.pos() - start, 0));
                break;
            }
            // With the table of types missing, there is no point in going on.
            Err(e) if out.raw.len() < 2 => return Err(e),
            Err(e) => {
                out.problems.push(format!("Reading stopped at byte {start}: {e}."));
                break;
            }
        };
        let code = b.code().to_string();
        let body = if code == "DNA1" && b.len <= MOST_DNA && out.dna.is_none() {
            let mut dna = Vec::new();
            let n = s.read(b.len, &mut dna);
            out.dna = Some(dna);
            n
        } else {
            s.skip(b.len)
        };
        let end = s.pos();
        match b.pair() {
            Some(pair) => {
                if out.raw.len() >= MOST_ITEMS {
                    return Err(format!("the file has more than {MOST_ITEMS} items"));
                }
                out.raw.push(Raw { kind: Kind::Data(pair), name: String::new(), old: b.old, start, bytes: end - start, blocks: 1, linked: &pair == b"ID" });
            }
            None if code == "DATA" => {
                if let Some(r) = out.raw.last_mut() {
                    r.bytes += end - start;
                    r.blocks += 1;
                }
            }
            None => out.raw.push(file(&file_part(&code), start, end - start, 1)),
        }
        match body {
            Ok(n) if n < b.len => {
                out.problems.push("The file ends too early. It was probably not copied or saved completely.".into());
                over = true;
            }
            Ok(_) => {}
            Err(e) if e == crate::source::STOPPED => return Err(e),
            Err(e) => {
                out.problems.push(format!("Reading stopped at byte {end}: {e}."));
                over = true;
            }
        }
        if code == "ENDB" {
            let rest = s.skip(u64::MAX >> 1).unwrap_or(0);
            if rest > 0 {
                out.raw.push(file("After the end", end, rest, 0));
            }
            over = true;
        }
    }
    out.inside = s.pos();
    Ok(out)
}

/// A block of the item that is being read
struct Piece {
    old: u64,
    len: u64,
    kind: i32,
    count: u64,
    /// Where its bytes are in the store, and how many of them were kept
    from: usize,
    kept: usize,
    start: u64,
}

/// A type with everything that is asked of it again and again
struct Shape<'a> {
    s: &'a Struct,
    pointers: Vec<Pointer>,
    /// Those that can lead to another item
    out: Vec<usize>,
}

struct Second<'a> {
    dna: &'a Dna,
    shapes: HashMap<i32, Option<Shape<'a>>>,
    /// Items by their old address
    ids: HashMap<u64, u32>,
    rules: Rules,
    /// Of the item that is being read
    pieces: Vec<Piece>,
    store: Vec<u8>,
    /// Contents, length and number of the piece
    hashes: Vec<(u128, u64, usize)>,
    cut: bool,
}

/// What reading an item gave
#[derive(Default)]
struct Read {
    name: Option<String>,
    library: u64,
    flags: i64,
    asset: bool,
    uses: Vec<u32>,
    parts: Vec<Part>,
    numbers: BTreeMap<&'static str, u64>,
    packed: Vec<Packed>,
    links: Vec<Link>,
    repeats: Vec<Repeat>,
}

impl<'a> Second<'a> {
    fn shape(&mut self, kind: i32) -> Option<&Shape<'a>> {
        let dna = self.dna;
        self.shapes
            .entry(kind)
            .or_insert_with(|| {
                let s = dna.of(kind)?;
                let pointers = dna.pointers(s);
                let to_item = |p: &Pointer| {
                    // A shape key names its mesh, and a part names its owner. That is no use of it.
                    let back = (s.name == "Key" && p.path == "from") || p.path.ends_with("owner_id");
                    let item = matches!(p.kind.as_str(), "void" | "ID") || dna.get(&p.kind).is_none_or(|t| t.fields.first().is_some_and(|f| f.kind == "ID"));
                    item && !back
                };
                let out = (0..pointers.len()).filter(|i| to_item(&pointers[*i])).collect();
                Some(Shape { s, pointers, out })
            })
            .as_ref()
    }

    fn take(&mut self, src: &mut Source, b: &Block, media: bool, watch: &Watch) -> Result<(), String> {
        let first = self.pieces.is_empty();
        let keep = match self.shape(b.kind) {
            Some(s) if first || !s.pointers.is_empty() || s.s.name == "StripElem" => b.len.min(LOOK_BLOCK),
            Some(_) => 0,
            None if b.len <= LIST => b.len,
            None if media => HEAD,
            None => 0,
        };
        let room = LOOK_ITEM.saturating_sub(self.store.len()) as u64;
        self.cut |= keep > room;
        let keep = keep.min(room);
        let (from, start) = (self.store.len(), src.pos());
        let mut hash = (b.len >= LARGE).then(Xxh3::new);
        let mut left = b.len;
        while left > 0 {
            if watch.stop.load(Relaxed) {
                return Err(crate::source::STOPPED.into());
            }
            let got = src.some(left)?;
            if got.is_empty() {
                break;
            }
            let more = (keep as usize).saturating_sub(self.store.len() - from).min(got.len());
            self.store.extend_from_slice(&got[..more]);
            if let Some(h) = &mut hash {
                h.update(got);
            }
            left -= got.len() as u64;
        }
        if let Some(h) = hash {
            self.hashes.push((h.digest128(), b.len, self.pieces.len()));
        }
        if self.pieces.len() < MOST_BLOCKS {
            let kept = self.store.len() - from;
            self.pieces.push(Piece { old: b.old, len: b.len, kind: b.kind, count: b.count, from, kept, start });
        } else {
            self.cut = true;
        }
        Ok(())
    }

    /// Makes sense of the blocks of one item.
    fn finish(&mut self, kind: Kind, me: u32, header: u64, total: u64) -> Read {
        let pieces = std::mem::take(&mut self.pieces);
        let store = std::mem::take(&mut self.store);
        let mut out = Read::default();
        for p in &pieces {
            self.shape(p.kind);
        }
        let shapes = &self.shapes;
        let shape = |p: &Piece| shapes.get(&p.kind).and_then(Option::as_ref);
        let bytes = |p: &Piece| &store[p.from..p.from + p.kept];
        let dna = self.dna;
        let l = dna.layout;
        // In files with short pointers, other numbers look like pointers too easily.
        let list = if l.ptr == 8 { LIST } else { 4096 };

        // Connections to other items
        let mut uses = HashSet::new();
        for p in &pieces {
            let b = bytes(p);
            match shape(p) {
                Some(s) if !s.out.is_empty() => {
                    for e in b.chunks_exact(s.s.size) {
                        for i in &s.out {
                            if let Some(id) = l.pointer(e, s.pointers[*i].at).and_then(|v| self.ids.get(&v)) {
                                uses.insert(*id);
                            }
                        }
                    }
                }
                None if p.len <= list => {
                    let ids = b.chunks_exact(l.ptr).filter_map(|w| self.ids.get(&l.pointer(w, 0)?));
                    uses.extend(ids);
                }
                _ => {}
            }
        }
        uses.remove(&me);
        out.uses = uses.into_iter().collect();
        out.uses.sort_unstable();

        // What every block is, from the pointer that leads to it
        let place: HashMap<u64, u32> = pieces.iter().enumerate().rev().filter(|(_, p)| p.old != 0).map(|(i, p)| (p.old, i as u32)).collect();
        const NONE: u32 = u32::MAX;
        let mut label = vec![NONE; pieces.len()];
        let rules = &mut self.rules;
        rules.begin(kind);
        let text = |v: u64| -> String { place.get(&v).map(|i| &pieces[*i as usize]).map(|p| until_zero(&bytes(p)[..p.kept.min(1024)])).unwrap_or_default() };
        let mut todo = VecDeque::new();
        if !pieces.is_empty() {
            label[0] = rules.add(Label::plain("Basic settings"));
            todo.push_back(0u32);
        }
        while let Some(i) = todo.pop_front() {
            let p = &pieces[i as usize];
            let mine = label[i as usize];
            let mut lead = |v: u64, from: Option<(&Struct, &[u8], &Pointer)>, rules: &mut Rules| {
                let Some(&to) = place.get(&v).filter(|_| v != 0) else { return };
                if label[to as usize] == NONE {
                    let t = &pieces[to as usize];
                    label[to as usize] = rules.follow(dna, mine, from, shape(t).map(|s| s.s), &text);
                    todo.push_back(to);
                }
            };
            match shape(p) {
                Some(s) if !s.pointers.is_empty() => {
                    for e in bytes(p).chunks_exact(s.s.size) {
                        for q in &s.pointers {
                            if let Some(v) = l.pointer(e, q.at) {
                                lead(v, Some((s.s, e, q)), rules);
                            }
                        }
                    }
                }
                None if p.len <= list => bytes(p).chunks_exact(l.ptr).filter_map(|w| l.pointer(w, 0)).for_each(|v| lead(v, None, rules)),
                _ => {}
            }
        }
        let mut sums: Vec<(u64, u64)> = Vec::new();
        let (mut tally, mut seen) = (HashMap::<i32, (u64, u64)>::new(), 0);
        for (p, at) in pieces.iter().zip(&label) {
            let at = if *at == NONE { rules.lost(shape(p).map(|s| s.s)) } else { *at } as usize;
            if sums.len() <= at {
                sums.resize(at + 1, (0, 0));
            }
            sums[at].0 += p.len + header;
            sums[at].1 += 1;
            seen += p.len + header;
            let t = tally.entry(p.kind).or_default();
            t.0 += 1;
            t.1 += p.count;
        }
        let mut known = HashMap::new();
        for (hash, len, at) in &self.hashes {
            let Some(l) = label.get(*at).filter(|l| **l != NONE).map(|l| rules.part(*l as usize, *len, 1)) else { continue };
            match known.entry((*hash, *len, l.what.clone())) {
                std::collections::hash_map::Entry::Vacant(v) => {
                    v.insert(l.name);
                }
                std::collections::hash_map::Entry::Occupied(o) if !l.name.is_empty() && *o.get() != l.name => {
                    out.repeats.push(Repeat { what: l.what, name: l.name, of: o.get().clone(), bytes: *len });
                }
                _ => {}
            }
        }
        out.parts = sums.iter().enumerate().filter(|(_, s)| s.1 > 0).map(|(i, s)| rules.part(i, s.0, s.1)).collect();
        if total > seen {
            out.parts.push(Part { what: "Not looked into".into(), name: String::new(), bytes: total - seen, blocks: 0 });
        }
        out.parts.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| (&a.what, &a.name).cmp(&(&b.what, &b.name))));
        if out.parts.len() > MOST_PARTS {
            let rest = out.parts.split_off(MOST_PARTS - 1);
            let sum = |f: fn(&Part) -> u64| rest.iter().map(f).sum();
            out.parts.push(Part { what: format!("{} smaller parts", rest.len()), name: String::new(), bytes: sum(|p| p.bytes), blocks: sum(|p| p.blocks) });
        }

        // Numbers and names
        let by_name = |name: &str| tally.iter().filter(|(k, _)| dna.of(**k).is_some_and(|s| s.name == name)).fold((0, 0), |a, (_, t)| (a.0 + t.0, a.1 + t.1));
        let all = |name: &str| {
            let name = name.to_string();
            pieces
                .iter()
                .filter_map(move |p| shape(p).filter(|s| s.s.name == name).map(|s| (s.s, bytes(p))))
                .flat_map(|(s, b)| b.chunks_exact(s.size).map(move |e| (s, e)))
        };
        let Some((root, s)) = pieces.first().and_then(|p| Some((bytes(p), shape(p)?.s))) else { return out };
        let at = if s.name == "ID" { "" } else { "id." };
        let of = |f: &str| format!("{at}{f}");
        out.name = dna.text(s, root, &of("name"));
        out.library = dna.pointer(s, root, &of("lib")).unwrap_or(0);
        out.flags = dna.int(s, root, &of("flag")).unwrap_or(0);
        out.asset = dna.pointer(s, root, &of("asset_data")).is_some_and(|p| p != 0);
        let mut put = |what: &'static str, n: Option<i64>| {
            if let Some(n) = n.and_then(|n| u64::try_from(n).ok()).filter(|n| *n > 0) {
                out.numbers.insert(what, n);
            }
        };
        let int = |paths: &str| dna.int(s, root, paths);
        let blocks = |name: &str| Some(by_name(name).0 as i64);
        let count = |name: &str| Some(by_name(name).1.min(i64::MAX as u64) as i64);
        match &kind.code()[..] {
            "ME" => {
                put("vertices", int("totvert|verts_num"));
                put("edges", int("totedge|edges_num"));
                put("faces", int("totpoly|faces_num").filter(|n| *n > 0).or(int("totface|totface_legacy")));
                put("weights", count("MDeformWeight"));
                put("vertex_groups", blocks("bDeformGroup"));
                let (mut points, mut side) = (0, 0);
                for (s, e) in all("MDisps") {
                    let n = dna.int(s, e, "totdisp").unwrap_or(0).max(0);
                    points += n;
                    side = side.max((n as f64).sqrt() as u64);
                }
                put("multires_points", Some(points));
                // Corners of a face have 2^(level-1) + 1 points on a side.
                put("multires_level", (side > 1).then(|| (side - 1).ilog2() as i64 + 1));
            }
            "KE" => {
                put("shape_keys", blocks("KeyBlock"));
                put("points", all("KeyBlock").filter_map(|(s, e)| dna.int(s, e, "totelem")).max());
            }
            "AC" | "IP" => {
                put("channels", Some(by_name("FCurve").0 as i64).filter(|n| *n > 0).or(blocks("IpoCurve")));
                put("keyframes", count("BezTriple"));
                put("baked_points", count("FPoint"));
            }
            "CU" => put("points", Some(count("BezTriple").unwrap_or(0) + count("BPoint").unwrap_or(0))),
            "CV" => {
                put("points", int("geometry.point_size|geometry.point_num"));
                put("strands", int("geometry.curve_size|geometry.curve_num"));
            }
            "PT" => put("points", int("totpoint")),
            "GP" => put("drawings", blocks("GreasePencilDrawing")),
            "GD" => put("points", count("bGPDspoint")),
            "LT" => put("points", count("BPoint")),
            "AR" => put("bones", blocks("Bone")),
            "TX" => put("lines", blocks("TextLine")),
            "SN" | "SR" => put("areas", blocks("ScrArea")),
            "SC" => put("strips", blocks("Sequence").filter(|n| *n > 0)),
            "OB" => {
                let modifiers: u64 = tally
                    .iter()
                    .filter(|(k, _)| dna.of(**k).and_then(|s| s.fields.first()).is_some_and(|f| f.kind == "ModifierData" && !f.pointer))
                    .map(|(_, t)| t.0)
                    .sum();
                put("modifiers", Some(modifiers as i64));
                put("vertex_groups", blocks("bDeformGroup"));
            }
            _ => {}
        }
        put("nodes", blocks("bNode"));
        put("cached_frames", blocks("PTCacheMem"));

        // Packed files, and links to files that are not packed
        for (s, e) in all("PackedFile") {
            let Some(p) = dna.pointer(s, e, "data").and_then(|v| place.get(&v)).map(|i| &pieces[*i as usize]) else { continue };
            let media = media::look(bytes(p)).unwrap_or(Media { format: "unknown", size: None });
            out.packed.push(Packed { media, at: p.start, bytes: p.len });
        }
        out.packed.sort_by_key(|p| std::cmp::Reverse(p.bytes));
        if let Some((w, h)) = out.packed.first().and_then(|p| p.media.size) {
            out.numbers.extend([("width", w as u64), ("height", h as u64)]);
        }
        let mut link = |path: Option<String>, what| {
            if let Some(path) = path.filter(|p| !p.is_empty()) {
                out.links.push(Link { path, what, found: Found::Unchecked });
            }
        };
        let packed = by_name("PackedFile").0 > 0;
        let path = || dna.text(s, root, "filepath|name");
        match &kind.code()[..] {
            "IM" if !packed => match int("source") {
                Some(1 | 3) => link(path(), Linked::File),
                Some(2) => link(path(), Linked::Sequence),
                Some(6) => link(path(), Linked::Tiles),
                _ => {}
            },
            "SO" | "LI" if !packed => link(path(), Linked::File),
            // The built-in font has no file.
            "VF" if !packed => link(path().filter(|p| p != "<builtin>"), Linked::File),
            "VO" | "CF" if !packed => link(path(), if int("is_sequence").unwrap_or(0) != 0 { Linked::Sequence } else { Linked::File }),
            "MC" => link(path(), if int("source") == Some(1) { Linked::Sequence } else { Linked::File }),
            "TX" => link(dna.pointer(s, root, "filepath|name").map(&text), Linked::File),
            "SC" => {
                // A strip in the video editor has one folder, and one name for each picture.
                for (s, e) in
                    pieces.iter().filter_map(|p| Some((shape(p)?.s, bytes(p)))).filter(|(s, _)| s.field("dir").is_some() && s.field("stripdata").is_some())
                {
                    for e in e.chunks_exact(s.size) {
                        let dir = dna.text(s, e, "dirpath|dir").unwrap_or_default();
                        let names = dna.pointer(s, e, "stripdata").and_then(|v| place.get(&v)).map(|i| &pieces[*i as usize]);
                        if let Some((t, b)) = names.and_then(|p| Some((shape(p)?.s, bytes(p)))) {
                            for f in b.chunks_exact(t.size).take(100_000).filter_map(|e| dna.text(t, e, "filename|name")).filter(|f| !f.is_empty()) {
                                let slash = if dir.is_empty() || dir.ends_with(['/', '\\']) { "" } else { "/" };
                                link(Some(format!("{dir}{slash}{f}")), Linked::File);
                            }
                        }
                    }
                }
            }
            "OB" => {
                for (s, e) in all("PointCache") {
                    // Bit 9: read from a folder that the user chose
                    if dna.int(s, e, "flag").unwrap_or(0) & (1 << 9) != 0 {
                        link(dna.text(s, e, "path"), Linked::Folder);
                    }
                }
                for (s, e) in all("FluidDomainSettings") {
                    // Bits 1, 3, 5, 7 and 9: something is baked. The folder has a name before that, too.
                    if dna.int(s, e, "cache_flag").unwrap_or(0) & 0x2aa != 0 {
                        link(dna.text(s, e, "cache_directory"), Linked::Folder);
                    }
                }
                for (s, e) in all("MeshCacheModifierData") {
                    link(dna.text(s, e, "filepath"), Linked::File);
                }
                for (s, e) in all("OceanModifierData") {
                    if dna.int(s, e, "cached").unwrap_or(0) != 0 {
                        link(dna.text(s, e, "cachepath"), Linked::Folder);
                    }
                }
            }
            _ => {}
        }
        out
    }
}

/// The small picture in the block `TEST`: width, height and the rows from the bottom.
fn preview(l: crate::dna::Layout, b: &[u8]) -> Option<Preview> {
    let (w, h) = (u32::try_from(l.i32(b, 0)?).ok()?, u32::try_from(l.i32(b, 4)?).ok()?);
    if !(1..=1024).contains(&w) || !(1..=1024).contains(&h) {
        return None;
    }
    let rows = b.get(8..8 + 4 * (w * h) as usize)?;
    Some(Preview { size: [w, h], rgba: rows.chunks_exact(4 * w as usize).rev().flatten().copied().collect() })
}

pub fn weigh(path: &Path) -> Result<Report, String> {
    weigh_watched(path, &Arc::default())
}

pub fn weigh_watched(path: &Path, watch: &Arc<Watch>) -> Result<Report, String> {
    weigh_input(path, &path.into(), watch)
}

/// `path` is the name for the report. Files that are linked with a relative path are looked for next to it.
pub fn weigh_input(path: &Path, input: &Input, watch: &Arc<Watch>) -> Result<Report, String> {
    let mut s = Source::open(input, watch)?;
    watch.total.store(2 * s.on_disk, Relaxed);
    let (on_disk, packing) = (s.on_disk, s.packing);
    let mut one = first(&mut s)?;
    let marks = s.into_marks();
    let header = one.header;
    let dna = match &one.dna {
        Some(b) => Dna::parse(b, header.layout).map_err(|e| one.problems.push(format!("{}{}.", e[..1].to_uppercase(), &e[1..]))).ok(),
        None => {
            one.problems.push("The list of data types is missing, so there are no names, only kinds and sizes.".into());
            None
        }
    };
    let disk = |at: u64| if packing == Packing::None { at.min(on_disk) as f64 } else { place(&marks, at) };
    let mut items: Vec<Item> = one
        .raw
        .iter()
        .map(|r| Item {
            kind: r.kind,
            name: r.name.clone(),
            library: None,
            bytes: r.bytes,
            blocks: r.blocks,
            on_disk: disk(r.start + r.bytes) - disk(r.start),
            state: State::Used,
            fake_user: false,
            asset: false,
            uses: Vec::new(),
            used_by: Vec::new(),
            parts: Vec::new(),
            numbers: BTreeMap::new(),
            packed: Vec::new(),
            links: Vec::new(),
            copy_of: None,
            repeats: Vec::new(),
            hashes: Vec::new(),
        })
        .collect();
    let mut small = None;
    match dna {
        Some(dna) => {
            let mut ids = HashMap::new();
            for (i, r) in one.raw.iter().enumerate().filter(|(_, r)| r.old != 0 && r.kind != Kind::File) {
                ids.entry(r.old).or_insert(i as u32);
            }
            let mut two = Second {
                dna: &dna,
                shapes: HashMap::new(),
                ids,
                rules: Rules::default(),
                pieces: Vec::new(),
                store: Vec::new(),
                hashes: Vec::new(),
                cut: false,
            };
            let mut s = Source::open(input, watch)?;
            s.base = on_disk;
            let mut buf = Vec::new();
            let mut libraries = vec![0; items.len()];
            let mut read = |i: usize, r: &Raw| -> Result<(), String> {
                if s.pos() < r.start {
                    s.skip(r.start - s.pos())?;
                }
                if r.kind == Kind::File {
                    if r.blocks > 0 && r.name == file_part("TEST") && small.is_none() && r.bytes < 8 << 20 {
                        s.skip(header.block_header())?;
                        s.read(r.bytes - header.block_header(), &mut buf)?;
                        small = preview(header.layout, &buf);
                    }
                    return Ok(());
                }
                let media = ["IM", "SO", "VF", "VO", "LI"].iter().any(|c| r.kind.is(c));
                let mut head = Vec::new();
                for _ in 0..r.blocks {
                    match header.next(&mut s, &mut head)? {
                        Next::Block(b) => two.take(&mut s, &b, media, watch)?,
                        _ => break,
                    }
                }
                let got = two.finish(r.kind, i as u32, header.block_header(), r.bytes);
                let item = &mut items[i];
                let full = got.name.unwrap_or_default();
                let (letters, name) = full.split_at_checked(2).unwrap_or(("", &full));
                if r.linked && letters.len() == 2 {
                    item.kind = Kind::Data([letters.as_bytes()[0], letters.as_bytes()[1]]);
                }
                item.name = name.into();
                item.fake_user = got.flags & (1 << 9) != 0;
                item.asset = got.asset;
                item.uses = got.uses;
                item.parts = got.parts;
                item.numbers = got.numbers;
                item.packed = got.packed;
                item.links = got.links;
                item.repeats = got.repeats;
                item.hashes = std::mem::take(&mut two.hashes).into_iter().map(|(h, len, _)| (h, len)).collect();
                libraries[i] = got.library;
                Ok(())
            };
            for (i, r) in one.raw.iter().enumerate() {
                match read(i, r) {
                    Ok(()) => {}
                    Err(e) if e == crate::source::STOPPED => return Err(e),
                    Err(e) => {
                        let e = format!("Names and contents could only be read up to byte {}: {e}.", r.start);
                        one.problems.push(e);
                        items[i..].iter_mut().filter(|i| i.name.is_empty()).for_each(|i| i.name = "(not read)".into());
                        break;
                    }
                }
            }
            if two.cut {
                one.problems.push("Parts of the file are so large that they were only weighed, not looked into.".into());
            }
            for i in 0..items.len() {
                if let Some(&lib) = two.ids.get(&libraries[i]).filter(|_| one.raw[i].linked) {
                    let l = &items[lib as usize];
                    let name = l.links.first().map_or(&l.name, |l| &l.path).clone();
                    items[i].library = Some(name);
                    // The link needs the library.
                    items[i].uses.push(lib);
                }
            }
            connect(&mut items);
            find_copies(&mut items);
        }
        None => {
            for (n, i) in items.iter_mut().filter(|i| i.kind != Kind::File).enumerate() {
                i.name = format!("number {}", n + 1);
            }
        }
    }
    watch.done.store(watch.total.load(Relaxed), Relaxed);
    let mut r = Report {
        path: path.to_path_buf(),
        on_disk,
        inside: one.inside,
        packing,
        version: header.version_name(),
        items,
        preview: small,
        problems: one.problems,
    };
    crate::links::check(&mut r);
    Ok(r)
}

/// Goes from the scenes to everything they need, then from the windows, then from what is only kept.
fn connect(items: &mut [Item]) {
    for i in 0..items.len() {
        for u in items[i].uses.clone() {
            items[u as usize].used_by.push(i as u32);
        }
    }
    let mut state = vec![None; items.len()];
    let from = |state: &mut Vec<Option<State>>, begin: Vec<usize>, s: State| {
        let mut todo = begin;
        while let Some(i) = todo.pop() {
            if state[i].is_none() {
                state[i] = Some(s);
                todo.extend(items[i].uses.iter().map(|u| *u as usize));
            }
        }
    };
    let all = |f: &dyn Fn(&Item) -> bool| (0..items.len()).filter(|i| f(&items[*i])).collect::<Vec<_>>();
    from(&mut state, all(&|i| i.kind.is("SC") && !i.is_linked() || i.kind == Kind::File), State::Used);
    // Windows are not something a user cleans up.
    for i in all(&|i| i.kind.is_window()) {
        let shows = items[i].uses.iter().map(|u| *u as usize).collect();
        state[i] = Some(State::Used);
        from(&mut state, shows, State::Window);
    }
    from(&mut state, all(&|i| i.asset), State::Asset);
    from(&mut state, all(&|i| i.fake_user), State::Kept);
    for (i, s) in items.iter_mut().zip(state) {
        // An empty library is a link without anything taken from it.
        i.state = s.unwrap_or(State::Unused);
    }
}

/// Items whose large blocks are nearly all found in an earlier item of the same kind
fn find_copies(items: &mut [Item]) {
    let mut owner: HashMap<(Kind, u128, u64), u32> = HashMap::new();
    for i in 0..items.len() {
        let mut same: HashMap<u32, u64> = HashMap::new();
        let mut new = Vec::new();
        for (h, len) in &items[i].hashes {
            match owner.get(&(items[i].kind, *h, *len)) {
                Some(o) if *o != i as u32 => *same.entry(*o).or_default() += len,
                _ => new.push((items[i].kind, *h, *len)),
            }
        }
        for n in new {
            owner.entry(n).or_insert(i as u32);
        }
        let best = same.into_iter().max_by_key(|(o, n)| (*n, std::cmp::Reverse(*o)));
        if let Some((o, _)) = best.filter(|(_, n)| *n as f64 >= 0.8 * items[i].bytes as f64) {
            items[i].copy_of = Some(o);
        }
    }
}

/// Reads bytes out of the unpacked file, for a look at a packed picture.
pub fn bytes_at(input: &Input, at: u64, len: u64) -> Result<Vec<u8>, String> {
    let mut s = Source::open(input, &Arc::default())?;
    s.skip(at)?;
    let mut out = Vec::new();
    s.read(len, &mut out)?;
    Ok(out)
}
