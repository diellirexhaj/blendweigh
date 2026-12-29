//! What a packed picture or sound is, from its first bytes. Nothing is decoded.

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Media {
    pub format: &'static str,
    /// Pixels of a picture
    pub size: Option<(u32, u32)>,
}

fn be16(b: &[u8], at: usize) -> Option<u32> {
    Some(u16::from_be_bytes(b.get(at..at + 2)?.try_into().ok()?) as u32)
}

fn be32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

fn le16(b: &[u8], at: usize) -> Option<u32> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?) as u32)
}

fn le24(b: &[u8], at: usize) -> Option<u32> {
    let b = b.get(at..at + 3)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], 0]))
}

fn le32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

/// Goes from marker to marker until the one with the size.
fn jpeg(b: &[u8]) -> Option<(u32, u32)> {
    let mut at = 2;
    loop {
        while *b.get(at)? != 0xff {
            at += 1;
        }
        while *b.get(at)? == 0xff {
            at += 1;
        }
        let marker = b[at];
        at += 1;
        match marker {
            0xc0..=0xcf if ![0xc4, 0xc8, 0xcc].contains(&marker) => return Some((be16(b, at + 5)?, be16(b, at + 3)?)),
            0xd0..=0xd9 | 0x01 => {}
            0xda => return None,
            _ => at += be16(b, at)?.max(2) as usize,
        }
    }
}

fn webp(b: &[u8]) -> Option<(u32, u32)> {
    match b.get(12..16)? {
        b"VP8X" => Some((le24(b, 24)? + 1, le24(b, 27)? + 1)),
        b"VP8L" => {
            let v = le32(b, 21)?;
            Some(((v & 0x3fff) + 1, (v >> 14 & 0x3fff) + 1))
        }
        b"VP8 " => Some((le16(b, 26)? & 0x3fff, le16(b, 28)? & 0x3fff)),
        _ => None,
    }
}

/// Goes through the attributes in front of the pixels until `dataWindow`.
fn exr(b: &[u8]) -> Option<(u32, u32)> {
    let mut at = 8;
    let word = |at: usize| b.get(at..)?.iter().take(256).position(|c| *c == 0).map(|n| &b[at..at + n]);
    loop {
        let name = word(at)?;
        if name.is_empty() {
            return None;
        }
        at += name.len() + 1;
        at += word(at)?.len() + 1;
        let size = le32(b, at)? as usize;
        at += 4;
        if name == b"dataWindow" {
            let n = |i: usize| le32(b, at + 4 * i).map(|v| v as i32 as i64);
            let side = |a: i64, b: i64| u32::try_from(b - a + 1).ok();
            return Some((side(n(0)?, n(2)?)?, side(n(1)?, n(3)?)?));
        }
        at = at.checked_add(size)?;
    }
}

fn tiff(b: &[u8]) -> Option<(u32, u32)> {
    let big = b[0] == b'M';
    let n16 = |at| if big { be16(b, at) } else { le16(b, at) };
    let n32 = |at| if big { be32(b, at) } else { le32(b, at) };
    let dir = n32(4)? as usize;
    let (mut w, mut h) = (None, None);
    for i in 0..n16(dir)? as usize {
        let e = dir.checked_add(2 + 12 * i)?;
        let value = if n16(e + 2)? == 3 { n16(e + 8) } else { n32(e + 8) };
        match n16(e)? {
            256 => w = value,
            257 => h = value,
            _ => {}
        }
    }
    Some((w?, h?))
}

/// Radiance: the size stands in a line like `-Y 1024 +X 2048`.
fn hdr(b: &[u8]) -> Option<(u32, u32)> {
    let text = &b[..b.len().min(4096)];
    let line = text.split(|c| *c == b'\n').find(|l| l.starts_with(b"-Y ") || l.starts_with(b"+Y "))?;
    let line = std::str::from_utf8(line).ok()?;
    let mut n = line.split_whitespace().filter_map(|w| w.parse().ok());
    let h = n.next()?;
    Some((n.next()?, h))
}

pub fn look(b: &[u8]) -> Option<Media> {
    let m = |format, size| Some(Media { format, size });
    match b {
        _ if b.starts_with(b"\x89PNG\r\n\x1a\n") => m("PNG", be32(b, 16).zip(be32(b, 20))),
        _ if b.starts_with(&[0xff, 0xd8, 0xff]) => m("JPEG", jpeg(b)),
        _ if b.starts_with(b"RIFF") && b.get(8..12) == Some(b"WEBP") => m("WebP", webp(b)),
        _ if b.starts_with(b"RIFF") && b.get(8..12) == Some(b"WAVE") => m("WAV", None),
        _ if b.starts_with(&[0x76, 0x2f, 0x31, 0x01]) => m("OpenEXR", exr(b)),
        _ if b.starts_with(b"II*\0") || b.starts_with(b"MM\0*") => m("TIFF", tiff(b)),
        _ if b.starts_with(b"#?R") => m("Radiance HDR", hdr(b)),
        _ if b.starts_with(b"BM") => m("BMP", le32(b, 18).zip(le32(b, 22)).map(|(w, h)| (w, (h as i32).unsigned_abs()))),
        _ if b.starts_with(b"DDS ") => m("DDS", le32(b, 16).zip(le32(b, 12))),
        _ if b.starts_with(b"\0\0\0\x0cjP  ") || b.starts_with(&[0xff, 0x4f, 0xff, 0x51]) => m("JPEG 2000", None),
        _ if b.starts_with(b"fLaC") => m("FLAC", None),
        _ if b.starts_with(b"OggS") => m("Ogg", None),
        _ if b.starts_with(b"ID3") || (b.len() > 2 && b[0] == 0xff && b[1] & 0xe0 == 0xe0) => m("MP3", None),
        _ if b.starts_with(b"OTTO") => m("OpenType", None),
        _ if b.starts_with(&[0, 1, 0, 0]) || b.starts_with(b"true") => m("TrueType", None),
        _ if b.starts_with(b"wOF2") => m("WOFF2", None),
        _ if b.starts_with(&[0x20, 0x42, 0x44, 0x56]) => m("OpenVDB", None),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn size(b: &[u8]) -> Option<(u32, u32)> {
        look(b)?.size
    }

    #[test]
    fn sizes_are_read_from_the_first_bytes() {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        png.extend([0, 0, 0x10, 0, 0, 0, 0x08, 0]);
        assert_eq!(size(&png), Some((4096, 2048)));
        let mut jpg = vec![0xff, 0xd8, 0xff, 0xe0, 0, 16];
        jpg.extend([0; 14]);
        jpg.extend([0xff, 0xc2, 0, 17, 8, 0x02, 0x00, 0x03, 0x00, 3]);
        assert_eq!(size(&jpg), Some((768, 512)));
        let mut exr = vec![0x76, 0x2f, 0x31, 0x01, 2, 0, 0, 0];
        exr.extend(b"compression\0compression\0\x01\0\0\0\x03dataWindow\0box2i\0\x10\0\0\0");
        for v in [0i32, 0, 1023, 511] {
            exr.extend(v.to_le_bytes());
        }
        assert_eq!(size(&exr), Some((1024, 512)));
        assert_eq!(size(b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y 512 +X 1024\n"), Some((1024, 512)));
        let mut webp = b"RIFF\0\0\0\0WEBPVP8X\x0a\0\0\0\0\0\0\0".to_vec();
        webp.extend([0xff, 0x07, 0, 0xff, 0x03, 0]);
        assert_eq!(size(&webp), Some((2048, 1024)));
        let mut tif = b"II*\0\x08\0\0\0\x02\0".to_vec();
        for (tag, v) in [(256u16, 640u32), (257, 480)] {
            tif.extend(tag.to_le_bytes());
            tif.extend([4, 0, 1, 0, 0, 0]);
            tif.extend(v.to_le_bytes());
        }
        assert_eq!(size(&tif), Some((640, 480)));
    }

    #[test]
    fn short_and_strange_files_do_no_harm() {
        let starts: [&[u8]; 9] =
            [b"\x89PNG\r\n\x1a\n", &[0xff, 0xd8, 0xff], b"RIFF\0\0\0\0WEBP", b"II*\0", b"MM\0*", b"#?R", b"BM", b"DDS ", &[0x76, 0x2f, 0x31, 0x01]];
        for s in starts {
            for n in 0..80 {
                for fill in [0u8, 0xff, 7] {
                    let mut b = s.to_vec();
                    b.resize(s.len() + n, fill);
                    let _ = look(&b);
                }
            }
        }
        assert_eq!(look(b"hello"), None);
    }
}
