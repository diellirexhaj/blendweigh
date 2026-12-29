//! The list of data types that every .blend file carries in its block `DNA1`. It says where each
//! field lies, so files of any version can be read without knowing the version.

use std::collections::HashMap;

/// How numbers are written in the file
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    /// Bytes of a pointer, 4 or 8
    pub ptr: usize,
    pub big: bool,
}

impl Layout {
    fn bytes<const N: usize>(self, b: &[u8], at: usize) -> Option<[u8; N]> {
        let mut v: [u8; N] = b.get(at..at.checked_add(N)?)?.try_into().ok()?;
        if self.big {
            v.reverse();
        }
        Some(v)
    }

    pub fn u16(self, b: &[u8], at: usize) -> Option<u16> {
        self.bytes(b, at).map(u16::from_le_bytes)
    }

    pub fn i32(self, b: &[u8], at: usize) -> Option<i32> {
        self.bytes(b, at).map(i32::from_le_bytes)
    }

    pub fn i64(self, b: &[u8], at: usize) -> Option<i64> {
        self.bytes(b, at).map(i64::from_le_bytes)
    }

    pub fn pointer(self, b: &[u8], at: usize) -> Option<u64> {
        if self.ptr == 8 { self.bytes(b, at).map(u64::from_le_bytes) } else { self.bytes(b, at).map(u32::from_le_bytes).map(u64::from) }
    }
}

#[derive(Debug)]
pub struct Field {
    /// Without stars and brackets
    pub name: String,
    pub kind: String,
    pub at: usize,
    pub pointer: bool,
    /// How many there are in a row
    pub count: usize,
    /// The type, if it is a struct that lies in this one
    inside: Option<usize>,
}

#[derive(Debug)]
pub struct Struct {
    pub name: String,
    pub size: usize,
    pub fields: Vec<Field>,
    by_name: HashMap<String, usize>,
}

impl Struct {
    pub fn field(&self, name: &str) -> Option<&Field> {
        self.by_name.get(name).map(|i| &self.fields[*i])
    }
}

/// A pointer in a struct, also in the structs that lie in it
#[derive(Clone, Debug)]
pub struct Pointer {
    pub at: usize,
    /// Names from the outside to the inside, like `modifiers.first`
    pub path: String,
    /// The type it points to, `void` if the file does not say
    pub kind: String,
}

#[derive(Debug)]
pub struct Dna {
    pub layout: Layout,
    pub structs: Vec<Struct>,
    by_name: HashMap<String, usize>,
    /// Whether there is a pointer in it, at any depth
    holds: Vec<bool>,
}

/// More than any version has. Blender 5.2 has about 1,000 structs.
const MOST: usize = 200_000;
/// Pointers in one struct, with those of the structs in it
const MOST_POINTERS: usize = 4096;

struct Reader<'a> {
    b: &'a [u8],
    at: usize,
    l: Layout,
}

impl Reader<'_> {
    fn tag(&mut self, want: &[u8; 4]) -> Option<()> {
        let ok = self.b.get(self.at..self.at + 4)? == want;
        self.at += 4;
        ok.then_some(())
    }

    fn count(&mut self) -> Option<usize> {
        let n = self.l.i32(self.b, self.at)?;
        self.at += 4;
        usize::try_from(n).ok().filter(|n| *n <= MOST)
    }

    fn short(&mut self) -> Option<usize> {
        let n = self.l.u16(self.b, self.at)?;
        self.at += 2;
        Some(n as usize)
    }

    fn texts(&mut self) -> Option<Vec<String>> {
        let n = self.count()?;
        let mut out = Vec::new();
        for _ in 0..n {
            let rest = self.b.get(self.at..)?;
            let end = rest.iter().take(1024).position(|c| *c == 0)?;
            out.push(String::from_utf8_lossy(&rest[..end]).into_owned());
            self.at += end + 1;
        }
        Some(out)
    }

    fn align(&mut self) {
        self.at = self.at.next_multiple_of(4);
    }
}

/// `*next` is a pointer called next, `loc[3]` are three of loc, `(*call)()` is a pointer too.
fn split(name: &str) -> (String, bool, usize) {
    let pointer = name.starts_with(['*', '(']);
    let bare = name.trim_start_matches(['*', '(']);
    let end = bare.find(['[', ')']).unwrap_or(bare.len());
    let mut count = 1usize;
    for part in name.split('[').skip(1) {
        let n = part.split(']').next().and_then(|n| n.trim().parse::<usize>().ok()).unwrap_or(1);
        count = count.saturating_mul(n);
    }
    (bare[..end].to_string(), pointer, count)
}

impl Dna {
    pub fn parse(b: &[u8], layout: Layout) -> Result<Self, String> {
        Self::read(b, layout).ok_or_else(|| "the list of data types (DNA1) is damaged".into())
    }

    fn read(b: &[u8], layout: Layout) -> Option<Self> {
        let mut r = Reader { b, at: 0, l: layout };
        r.tag(b"SDNA")?;
        r.tag(b"NAME")?;
        let names = r.texts()?;
        r.align();
        r.tag(b"TYPE")?;
        let types = r.texts()?;
        r.align();
        r.tag(b"TLEN")?;
        let sizes: Vec<usize> = (0..types.len()).map(|_| r.short()).collect::<Option<_>>()?;
        r.align();
        r.tag(b"STRC")?;
        let n = r.count()?;
        let names: Vec<_> = names.iter().map(|n| split(n)).collect();
        let (mut raw, mut struct_of) = (Vec::new(), HashMap::new());
        for i in 0..n {
            let (kind, fields) = (r.short()?, r.short()?);
            let fields: Vec<(usize, usize)> = (0..fields).map(|_| Some((r.short()?, r.short()?))).collect::<Option<_>>()?;
            struct_of.insert(kind, i);
            raw.push((kind, fields));
        }
        let mut structs = Vec::new();
        for (kind, list) in raw {
            let (mut at, mut fields, mut by_name) = (0usize, Vec::new(), HashMap::new());
            for (t, n) in list {
                let (name, pointer, count) = names.get(n)?.clone();
                let one = if pointer { layout.ptr } else { *sizes.get(t)? };
                let inside = if pointer { None } else { struct_of.get(&t).copied() };
                by_name.insert(name.clone(), fields.len());
                fields.push(Field { name, kind: types.get(t)?.clone(), at, pointer, count, inside });
                at = at.checked_add(one.checked_mul(count)?)?;
            }
            structs.push(Struct { name: types.get(kind)?.clone(), size: *sizes.get(kind)?, fields, by_name });
        }
        let by_name = structs.iter().enumerate().map(|(i, s)| (s.name.clone(), i)).collect();
        let holds = with_pointers(&structs);
        Some(Self { layout, structs, by_name, holds })
    }

    pub fn get(&self, name: &str) -> Option<&Struct> {
        self.by_name.get(name).map(|i| &self.structs[*i])
    }

    /// The struct of a block. Type 0 means bytes without a type, in all versions.
    pub fn of(&self, index: i32) -> Option<&Struct> {
        self.structs.get(usize::try_from(index).ok()?).filter(|s| index > 0 && s.size > 0)
    }

    /// Where a field is. The names of structs in structs are put together with a dot: `id.name`.
    pub fn find<'a>(&'a self, s: &'a Struct, path: &str) -> Option<(usize, &'a Field)> {
        let (mut s, mut at) = (s, 0);
        let mut parts = path.split('.').peekable();
        while let Some(p) = parts.next() {
            let f = s.field(p)?;
            at += f.at;
            if parts.peek().is_none() {
                return Some((at, f));
            }
            s = self.structs.get(f.inside?)?;
        }
        None
    }

    /// The first of these fields that this version has.
    fn any<'a>(&'a self, s: &'a Struct, paths: &str) -> Option<(usize, &'a Field)> {
        paths.split('|').find_map(|p| self.find(s, p))
    }

    /// A whole number of any size. `paths` may hold several names with `|` between them, because
    /// fields got new names over the years.
    pub fn int(&self, s: &Struct, b: &[u8], paths: &str) -> Option<i64> {
        let (at, f) = self.any(s, paths)?;
        if f.pointer {
            return None;
        }
        Some(match f.kind.as_str() {
            "char" | "uchar" => *b.get(at)? as i64,
            "int8_t" => *b.get(at)? as i8 as i64,
            "short" => self.layout.u16(b, at)? as i16 as i64,
            "ushort" => self.layout.u16(b, at)? as i64,
            "int" => self.layout.i32(b, at)? as i64,
            "int64_t" | "uint64_t" => self.layout.i64(b, at)?,
            _ => return None,
        })
    }

    pub fn pointer(&self, s: &Struct, b: &[u8], paths: &str) -> Option<u64> {
        let (at, f) = self.any(s, paths)?;
        f.pointer.then(|| self.layout.pointer(b, at)).flatten()
    }

    /// Text that lies in the struct itself.
    pub fn text(&self, s: &Struct, b: &[u8], paths: &str) -> Option<String> {
        let (at, f) = self.any(s, paths)?;
        (!f.pointer && f.kind == "char").then(|| until_zero(b.get(at..at.saturating_add(f.count).min(b.len())).unwrap_or_default()))
    }

    /// All pointers of a struct. Those that only hold the data together inside of Blender are left out.
    pub fn pointers(&self, s: &Struct) -> Vec<Pointer> {
        let mut out = Vec::new();
        self.collect(s, 0, "", 0, &mut out);
        out
    }

    fn collect(&self, s: &Struct, base: usize, path: &str, depth: usize, out: &mut Vec<Pointer>) {
        for f in &s.fields {
            // Neighbours in Blender's lists of everything, and places in memory that mean nothing in a file
            let inner = matches!(f.name.as_str(), "next" | "prev" | "newid" | "lib" | "orig_id" | "py_instance" | "runtime");
            if (s.name == "ID" && inner) || f.name.starts_with("_pad") {
                continue;
            }
            let full = if path.is_empty() { f.name.clone() } else { format!("{path}.{}", f.name) };
            if f.pointer {
                for i in 0..f.count {
                    if out.len() >= MOST_POINTERS {
                        return;
                    }
                    out.push(Pointer { at: base + f.at + i * self.layout.ptr, path: full.clone(), kind: f.kind.clone() });
                }
            } else if let Some(inside) = f.inside.filter(|i| depth < 12 && self.holds[*i]).map(|i| &self.structs[i]) {
                for i in 0..f.count {
                    let before = out.len();
                    if before >= MOST_POINTERS {
                        return;
                    }
                    self.collect(inside, base + f.at + i * inside.size, &full, depth + 1, out);
                    if out.len() == before {
                        break;
                    }
                }
            }
        }
    }
}

/// Goes from the structs with pointers of their own outwards. A damaged file can hold circles.
fn with_pointers(structs: &[Struct]) -> Vec<bool> {
    let mut outside = vec![Vec::new(); structs.len()];
    for (i, s) in structs.iter().enumerate() {
        for f in s.fields.iter().filter_map(|f| f.inside) {
            outside[f].push(i);
        }
    }
    let mut holds: Vec<bool> = structs.iter().map(|s| s.fields.iter().any(|f| f.pointer)).collect();
    let mut todo: Vec<usize> = (0..structs.len()).filter(|i| holds[*i]).collect();
    while let Some(i) = todo.pop() {
        for o in &outside[i] {
            if !std::mem::replace(&mut holds[*o], true) {
                todo.push(*o);
            }
        }
    }
    holds
}

/// Text up to the first zero, without characters that would confuse a screen.
pub fn until_zero(b: &[u8]) -> String {
    let end = b.iter().position(|c| *c == 0).unwrap_or(b.len());
    clean(&String::from_utf8_lossy(&b[..end]))
}

/// Without control characters: a name could otherwise change the colours or the title of a terminal.
pub fn clean(s: &str) -> String {
    s.chars().map(|c| if c.is_control() || ('\u{202a}'..='\u{202e}').contains(&c) || ('\u{2066}'..='\u{2069}').contains(&c) { '\u{fffd}' } else { c }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_split() {
        assert_eq!(split("*next"), ("next".into(), true, 1));
        assert_eq!(split("**mat"), ("mat".into(), true, 1));
        assert_eq!(split("loc[3]"), ("loc".into(), false, 3));
        assert_eq!(split("m[4][4]"), ("m".into(), false, 16));
        assert_eq!(split("*rect[2]"), ("rect".into(), true, 2));
        assert_eq!(split("(*call)()"), ("call".into(), true, 1));
    }

    #[test]
    fn nothing_in_a_name_reaches_the_terminal() {
        assert_eq!(until_zero(b"a\x1b[31mb\0c"), "a\u{fffd}[31mb");
        assert_eq!(clean("x\u{202e}y"), "x\u{fffd}y");
    }

    #[test]
    fn rubbish_is_an_error() {
        let l = Layout { ptr: 8, big: false };
        for b in [&b""[..], b"SDNA", b"SDNANAME\xff\xff\xff\xff", b"SDNANAME\xff\xff\xff\x7f", b"SDNANAME\x01\0\0\0abc"] {
            assert!(Dna::parse(b, l).is_err());
        }
    }
}
