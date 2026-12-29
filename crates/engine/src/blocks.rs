//! The outer shape of a .blend file: a short header, then blocks one after the other.

use crate::dna::Layout;
use crate::source::Source;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    pub layout: Layout,
    /// 502 is Blender 5.2, 293 is 2.93
    pub version: u32,
    /// Bytes of the header itself
    pub size: u64,
    /// Block headers of 32 bytes, since Blender 5.0
    wide: bool,
}

pub const NOT_BLEND: &str = "this is not a .blend file";

fn digits(b: &[u8]) -> Option<u32> {
    std::str::from_utf8(b).ok().filter(|t| t.bytes().all(|c| c.is_ascii_digit()))?.parse().ok()
}

impl Header {
    /// `BLENDER-v404` before 5.0, `BLENDER17-01v0502` since then.
    pub fn read(s: &mut Source) -> Result<Self, String> {
        let mut b = Vec::new();
        s.read(12, &mut b)?;
        if !b.starts_with(b"BLENDER") {
            return Err(NOT_BLEND.into());
        }
        if b.len() < 12 {
            return Err("the file ends within its first line".into());
        }
        let odd = || format!("the first line of the file is {:?}, which this program does not know", String::from_utf8_lossy(&b));
        if b[7].is_ascii_digit() {
            let size = digits(&b[7..9]).ok_or_else(odd)?;
            let format = digits(&b[10..12]).ok_or_else(odd)?;
            if b[9] != b'-' || format != 1 || !(17..=64).contains(&size) {
                return Err(odd());
            }
            let mut rest = Vec::new();
            s.read(size as u64 - 12, &mut rest)?;
            let version = rest.get(1..5).and_then(digits).ok_or_else(odd)?;
            if rest[0] != b'v' {
                return Err(odd());
            }
            return Ok(Self { layout: Layout { ptr: 8, big: false }, version, size: size as u64, wide: true });
        }
        let ptr = match b[7] {
            b'_' => 4,
            b'-' => 8,
            _ => return Err(odd()),
        };
        let big = match b[8] {
            b'v' => false,
            b'V' => true,
            _ => return Err(odd()),
        };
        Ok(Self { layout: Layout { ptr, big }, version: digits(&b[9..12]).ok_or_else(odd)?, size: 12, wide: false })
    }

    pub fn block_header(&self) -> u64 {
        match (self.wide, self.layout.ptr) {
            (true, _) => 32,
            (_, 8) => 24,
            _ => 20,
        }
    }

    /// As Blender writes it: 5.2, 3.0 or 2.93
    pub fn version_name(&self) -> String {
        let (a, b) = (self.version / 100, self.version % 100);
        if a >= 3 { format!("{a}.{b}") } else { format!("{a}.{b:02}") }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Block {
    /// Without zeros: `DATA`, `ME`, `DNA1`
    pub code: [u8; 4],
    pub len: u64,
    /// The address that the data had in memory. Pointers in the file mean this number.
    pub old: u64,
    pub kind: i32,
    pub count: u64,
}

impl Block {
    pub fn code(&self) -> &str {
        let n = self.code.iter().position(|c| *c == 0).unwrap_or(4);
        std::str::from_utf8(&self.code[..n]).unwrap_or("")
    }

    /// The two letters of a block that begins something with a name
    pub fn pair(&self) -> Option<[u8; 2]> {
        (self.code[0] != 0 && self.code[1] != 0 && self.code[2] == 0).then(|| [self.code[0], self.code[1]])
    }
}

pub enum Next {
    Block(Block),
    /// The file is over, although there should be more
    End,
    /// This cannot be the beginning of a block
    Broken,
}

impl Header {
    pub fn next(&self, s: &mut Source, buf: &mut Vec<u8>) -> Result<Next, String> {
        buf.clear();
        let size = self.block_header();
        if s.read(size, buf)? < size {
            return Ok(Next::End);
        }
        let (b, l) = (&buf[..], self.layout);
        let i32_at = |at| l.i32(b, at).unwrap_or(-1);
        let i64_at = |at| l.i64(b, at).unwrap_or(-1);
        let (kind, old, len, count) = match (self.wide, l.ptr) {
            (true, _) => (i32_at(4), l.pointer(b, 8), i64_at(16), i64_at(24)),
            (_, 8) => (i32_at(16), l.pointer(b, 8), i32_at(4) as i64, i32_at(20) as i64),
            _ => (i32_at(12), l.pointer(b, 8), i32_at(4) as i64, i32_at(16) as i64),
        };
        // Two letters come first or last, depending on the order of bytes.
        let mut code = [0; 4];
        let letters = b[..4].iter().filter(|c| **c != 0);
        letters.clone().zip(&mut code).for_each(|(c, to)| *to = *c);
        let good = matches!(letters.clone().count(), 2 | 4) && letters.clone().all(|c| c.is_ascii_alphanumeric());
        match (u64::try_from(len), u64::try_from(count)) {
            (Ok(len), Ok(count)) if good => Ok(Next::Block(Block { code, len, old: old.unwrap_or(0), kind, count })),
            _ => Ok(Next::Broken),
        }
    }
}
