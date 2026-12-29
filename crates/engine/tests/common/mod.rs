//! Builds small .blend files by hand, in every way that numbers have been written over the years.
#![allow(dead_code)]

use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Way {
    /// `BLENDER_v249`, 32-bit
    Short,
    /// `BLENDER_V249`, 32-bit, the order of a PowerPC
    ShortBig,
    /// `BLENDER-v404`
    Long,
    /// `BLENDER-V279`
    LongBig,
    /// `BLENDER17-01v0502`
    Wide,
}

pub const WAYS: [Way; 5] = [Way::Short, Way::ShortBig, Way::Long, Way::LongBig, Way::Wide];

impl Way {
    pub fn big(self) -> bool {
        matches!(self, Way::ShortBig | Way::LongBig)
    }

    pub fn ptr(self) -> usize {
        if matches!(self, Way::Short | Way::ShortBig) { 4 } else { 8 }
    }

    pub fn head(self) -> usize {
        match self {
            Way::Short | Way::ShortBig => 20,
            Way::Long | Way::LongBig => 24,
            Way::Wide => 32,
        }
    }

    fn put(self, out: &mut Vec<u8>, v: u64, n: usize) {
        let mut b = v.to_le_bytes()[..n].to_vec();
        if self.big() {
            b.reverse();
        }
        out.extend(b);
    }
}

/// Structs of the made-up version. Struct 0 stands for bytes without a type.
const STRUCTS: &[(&str, &[(&str, &str)])] = &[
    ("raw_data", &[]),
    ("ID", &[("void", "*next"), ("void", "*prev"), ("Library", "*lib"), ("char", "name[66]"), ("short", "flag"), ("int", "us")]),
    ("Library", &[("ID", "id"), ("char", "name[64]")]),
    ("Scene", &[("ID", "id"), ("ListBase", "base")]),
    ("ListBase", &[("void", "*first"), ("void", "*last")]),
    ("Base", &[("Base", "*next"), ("Base", "*prev"), ("Object", "*object")]),
    ("Object", &[("ID", "id"), ("ID", "*data"), ("float", "loc[3]"), ("int", "pad")]),
    ("Mesh", &[("ID", "id"), ("Material", "**mat"), ("MVert", "*mvert"), ("int", "totvert"), ("int", "totface")]),
    ("MVert", &[("float", "co[3]"), ("short", "no[3]"), ("char", "flag"), ("char", "weight")]),
    ("Material", &[("ID", "id"), ("float", "r"), ("int", "pad")]),
    ("Image", &[("ID", "id"), ("char", "name[64]"), ("short", "source"), ("short", "type"), ("int", "pad"), ("PackedFile", "*packedfile")]),
    ("PackedFile", &[("int", "size"), ("int", "seek"), ("void", "*data")]),
];

fn index(name: &str) -> i32 {
    STRUCTS.iter().position(|s| s.0 == name).unwrap() as i32
}

pub struct Maker {
    pub way: Way,
    pub out: Vec<u8>,
}

/// A value for a struct
pub enum V<'a> {
    P(u64),
    I(i64),
    T(&'a str),
}
use V::*;

impl Maker {
    pub fn new(way: Way) -> Self {
        let first: &[u8] = match way {
            Way::Short => b"BLENDER_v249",
            Way::ShortBig => b"BLENDER_V249",
            Way::Long => b"BLENDER-v404",
            Way::LongBig => b"BLENDER-V279",
            Way::Wide => b"BLENDER17-01v0502",
        };
        Self { way, out: first.to_vec() }
    }

    fn size(&self, kind: &str) -> usize {
        match kind {
            "char" => 1,
            "short" => 2,
            "int" | "float" => 4,
            "void" => 0,
            s => STRUCTS[index(s) as usize].1.iter().map(|(k, n)| self.field(k, n)).sum(),
        }
    }

    fn field(&self, kind: &str, name: &str) -> usize {
        let n = name.split_once('[').map_or(1, |(_, n)| n.trim_end_matches(']').parse().unwrap());
        n * if name.starts_with('*') { self.way.ptr() } else { self.size(kind) }
    }

    pub fn head(&mut self, code: &str, len: u64, old: u64, kind: i32, count: u64) {
        let w = self.way;
        // Two letters are a number and turn around, four letters stay as they are.
        let mut c = code.as_bytes().to_vec();
        if c.len() == 2 && w.big() {
            c = vec![0, 0, c[0], c[1]];
        }
        c.resize(4, 0);
        self.out.extend(c);
        let put = |v, n, out: &mut Vec<u8>| w.put(out, v, n);
        let kind = kind as u32 as u64;
        let list = match w {
            Way::Wide => [(kind, 4), (old, 8), (len, 8), (count, 8)],
            _ => [(len, 4), (old, w.ptr()), (kind, 4), (count, 4)],
        };
        list.into_iter().for_each(|(v, n)| put(v, n, &mut self.out));
    }

    pub fn raw(&mut self, code: &str, old: u64, kind: i32, count: u64, data: &[u8]) {
        self.head(code, data.len() as u64, old, kind, count);
        self.out.extend(data);
    }

    /// Fields that are not named are zero. A struct in a struct is written with a dot.
    pub fn bytes(&self, name: &str, values: &[(&str, V)]) -> Vec<u8> {
        let mut out = Vec::new();
        self.fill(name, "", values, &mut out);
        out
    }

    fn fill(&self, name: &str, before: &str, values: &[(&str, V)], out: &mut Vec<u8>) {
        for (k, f) in STRUCTS[index(name) as usize].1 {
            let bare = f.trim_start_matches('*').split('[').next().unwrap();
            let full = format!("{before}{bare}");
            let size = self.field(k, f);
            if !f.starts_with('*') && STRUCTS.iter().any(|s| s.0 == *k) {
                self.fill(k, &format!("{full}."), values, out);
                continue;
            }
            match values.iter().find(|v| v.0 == full).map(|v| &v.1) {
                Some(P(v)) => self.way.put(out, *v, size),
                Some(I(v)) => self.way.put(out, *v as u64, size),
                Some(T(t)) => {
                    let mut b = t.as_bytes().to_vec();
                    b.resize(size, 0);
                    out.extend(b);
                }
                None => out.resize(out.len() + size, 0),
            }
        }
    }

    pub fn put(&mut self, code: &str, old: u64, name: &str, values: &[(&str, V)]) {
        let b = self.bytes(name, values);
        self.raw(code, old, index(name), 1, &b);
    }

    pub fn dna(&mut self) {
        let w = self.way;
        let mut types: Vec<&str> = vec!["char", "short", "int", "float", "void"];
        types.extend(STRUCTS.iter().map(|s| s.0));
        let mut names: Vec<&str> = STRUCTS.iter().flat_map(|s| s.1.iter().map(|f| f.1)).collect();
        names.sort_unstable();
        names.dedup();
        let mut b = b"SDNANAME".to_vec();
        let texts = |b: &mut Vec<u8>, all: &[&str]| {
            w.put(b, all.len() as u64, 4);
            for t in all {
                b.extend(t.as_bytes());
                b.push(0);
            }
            b.resize(b.len().next_multiple_of(4), 0);
        };
        texts(&mut b, &names);
        b.extend(b"TYPE");
        texts(&mut b, &types);
        b.extend(b"TLEN");
        types.iter().for_each(|t| w.put(&mut b, self.size(t) as u64, 2));
        b.resize(b.len().next_multiple_of(4), 0);
        b.extend(b"STRC");
        w.put(&mut b, STRUCTS.len() as u64, 4);
        let at = |all: &[&str], t: &str| all.iter().position(|x| *x == t).unwrap() as u64;
        for (s, fields) in STRUCTS {
            w.put(&mut b, at(&types, s), 2);
            w.put(&mut b, fields.len() as u64, 2);
            for (k, f) in *fields {
                w.put(&mut b, at(&types, k), 2);
                w.put(&mut b, at(&names, f), 2);
            }
        }
        self.raw("DNA1", 1, 0, 1, &b);
    }

    pub fn end(&mut self) {
        self.head("ENDB", 0, 0, 0, 0);
    }

    pub fn store(&self, folder: &Path, name: &str) -> PathBuf {
        let f = folder.join(name);
        std::fs::write(&f, &self.out).unwrap();
        f
    }
}

/// A scene with one object, its mesh and its material, and things that no scene needs.
pub fn scene(way: Way) -> Maker {
    let mut m = Maker::new(way);
    m.raw("REND", 1, 0, 1, &[0; 32]);
    let mut picture = Vec::new();
    way.put(&mut picture, 2, 4);
    way.put(&mut picture, 1, 4);
    picture.extend([1, 2, 3, 255, 4, 5, 6, 255]);
    m.raw("TEST", 1, 0, 1, &picture);
    m.put("SC", 100, "Scene", &[("id.name", T("SCMain")), ("base.first", P(101)), ("base.last", P(101)), ("id.next", P(900))]);
    m.put("DATA", 101, "Base", &[("object", P(200))]);
    // The neighbour in Blender's list is no user: `next` names the spare mesh.
    m.put("OB", 200, "Object", &[("id.name", T("OBCube")), ("data", P(300)), ("id.next", P(400))]);
    m.put("ME", 300, "Mesh", &[("id.name", T("MECube")), ("mat", P(301)), ("mvert", P(302)), ("totvert", I(2000)), ("totface", I(6))]);
    let mut list = Vec::new();
    way.put(&mut list, 500, way.ptr());
    m.raw("DATA", 301, 0, 1, &list);
    let vertices: Vec<u8> = (0..40_000u32).map(|i| ((i * 7) >> 3) as u8).collect();
    m.raw("DATA", 302, index("MVert"), 2000, &vertices);
    // Kept by a fake user, with a material that only it needs. The same vertices again.
    m.put("ME", 400, "Mesh", &[("id.name", T("MEOld")), ("id.flag", I(512)), ("mat", P(401)), ("mvert", P(402)), ("totvert", I(2000))]);
    let mut list = Vec::new();
    way.put(&mut list, 501, way.ptr());
    m.raw("DATA", 401, 0, 1, &list);
    m.raw("DATA", 402, index("MVert"), 2000, &vertices);
    m.put("MA", 500, "Material", &[("id.name", T("MARed"))]);
    m.put("MA", 501, "Material", &[("id.name", T("MABlue"))]);
    m.put("MA", 502, "Material", &[("id.name", T("MANobody"))]);
    m.put("IM", 600, "Image", &[("id.name", T("IMGone")), ("id.flag", I(512)), ("name", T("//gone.png")), ("source", I(1))]);
    m.put("IM", 610, "Image", &[("id.name", T("IMPacked")), ("id.flag", I(512)), ("name", T("//in.png")), ("source", I(1)), ("packedfile", P(611))]);
    m.put("DATA", 611, "PackedFile", &[("size", I(24)), ("data", P(612))]);
    m.raw("DATA", 612, 0, 1, b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\x02\0\0\0\x01\0");
    m.put("LI", 700, "Library", &[("id.name", T("LIparts.blend")), ("name", T("//parts.blend"))]);
    m.put("ID", 800, "ID", &[("name", T("MEWheel")), ("lib", P(700))]);
    m.put("GLOB", 1, "ID", &[]);
    m.dna();
    m.end();
    m
}
