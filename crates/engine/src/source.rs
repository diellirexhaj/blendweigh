//! The bytes of a .blend file, unpacked while they are read: plain, gzip (before Blender 3.0) or
//! Zstandard. Only a few megabytes are in memory at a time, whatever the file claims.

use flate2::read::MultiGzDecoder;
use rayon::prelude::*;
use std::collections::VecDeque;
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

/// How the file is compressed as a whole
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Packing {
    None,
    Gzip,
    Zstd,
}

impl Packing {
    pub fn name(self) -> &'static str {
        match self {
            Packing::None => "not compressed",
            Packing::Gzip => "gzip",
            Packing::Zstd => "Zstandard",
        }
    }
}

/// How far a long read is, and a way to stop it from another thread
#[derive(Default)]
pub struct Watch {
    pub done: AtomicU64,
    pub total: AtomicU64,
    pub stop: AtomicBool,
}

pub const STOPPED: &str = "stopped";

/// A compressed file may not unpack to more than this. A small file can claim to hold any amount.
pub const MOST_INSIDE: u64 = 64 << 30;
/// Read at once from plain and gzip files, and the size of the frames that Blender writes
const STEP: usize = 1 << 20;
/// Unpacked at once, on several cores
const BATCH: u64 = 32 << 20;
/// Larger frames are unpacked piece by piece
const LARGEST_FRAME: u32 = 64 << 20;

#[derive(Clone, Copy)]
struct Frame {
    packed: u32,
    size: u32,
}

/// Where the bytes come from. Tests and the built-in example have them in memory.
#[derive(Clone)]
pub enum Input {
    Path(PathBuf),
    Bytes(Arc<[u8]>),
}

impl From<&Path> for Input {
    fn from(p: &Path) -> Self {
        Input::Path(p.into())
    }
}

trait Disk: Read + Seek + Send {}
impl<T: Read + Seek + Send> Disk for T {}

enum Kind {
    Plain(Box<dyn Disk>),
    /// Unpacked one after the other. Counts what it has taken from the disk.
    Flow(Box<dyn Read + Send>, Arc<AtomicU64>),
    /// Zstandard with a table of its frames, which is what Blender writes. Any frame can be read alone.
    Frames {
        file: Box<dyn Disk>,
        table: Arc<Vec<Frame>>,
        next: usize,
        ready: VecDeque<Vec<u8>>,
    },
}

pub struct Source {
    kind: Kind,
    pub packing: Packing,
    /// Size on disk
    pub on_disk: u64,
    chunk: Vec<u8>,
    at: usize,
    /// Place in the unpacked bytes
    pos: u64,
    /// Pairs of a place in the unpacked bytes and the place on disk that belongs to it
    marks: Vec<(u64, u64)>,
    watch: Arc<Watch>,
    most: u64,
    /// Added to what `watch` is told
    pub base: u64,
}

struct Counted(Box<dyn Disk>, Arc<AtomicU64>);

impl Read for Counted {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.0.read(buf)?;
        self.1.fetch_add(n as u64, Relaxed);
        Ok(n)
    }
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    b.get(at..at + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// The table at the end of the file, if it is there and fits the file exactly.
fn frame_table(file: &mut dyn Disk, on_disk: u64) -> std::io::Result<Option<Vec<Frame>>> {
    if on_disk < 17 {
        return Ok(None);
    }
    let mut foot = [0; 9];
    file.seek(SeekFrom::End(-9))?;
    file.read_exact(&mut foot)?;
    if u32_at(&foot, 5) != 0x8F92_EAB1 {
        return Ok(None);
    }
    let (count, entry) = (u32_at(&foot, 0) as u64, if foot[4] & 0x80 != 0 { 12 } else { 8 });
    let size = 8 + count * entry + 9;
    if size > on_disk {
        return Ok(None);
    }
    file.seek(SeekFrom::End(-(size as i64)))?;
    let mut table = vec![0; size as usize];
    file.read_exact(&mut table)?;
    if u32_at(&table, 0) != 0x184D_2A5E || u32_at(&table, 4) as u64 != size - 8 {
        return Ok(None);
    }
    let frames: Vec<Frame> = table[8..table.len() - 9].chunks_exact(entry as usize).map(|e| Frame { packed: u32_at(e, 0), size: u32_at(e, 4) }).collect();
    let packed: u64 = frames.iter().map(|f| f.packed as u64).sum();
    let fits = packed + size == on_disk && frames.iter().all(|f| f.size <= LARGEST_FRAME && f.packed <= LARGEST_FRAME * 2);
    Ok(fits.then_some(frames))
}

impl Source {
    pub fn open(input: &Input, watch: &Arc<Watch>) -> Result<Self, String> {
        let told = |e: std::io::Error| e.to_string();
        let (mut file, on_disk): (Box<dyn Disk>, u64) = match input {
            Input::Path(p) => {
                if p.is_dir() {
                    return Err("this is a folder".into());
                }
                let f = File::open(p).map_err(told)?;
                let len = f.metadata().map_err(told)?.len();
                (Box::new(f), len)
            }
            Input::Bytes(b) => (Box::new(std::io::Cursor::new(b.clone())), b.len() as u64),
        };
        let mut head = Vec::new();
        file.by_ref().take(4).read_to_end(&mut head).map_err(told)?;
        let counter = Arc::new(AtomicU64::new(0));
        let mut marks = Vec::new();
        let packing = if head.starts_with(&[0x1f, 0x8b]) {
            Packing::Gzip
        } else if head == [0x28, 0xb5, 0x2f, 0xfd] {
            Packing::Zstd
        } else {
            Packing::None
        };
        let table = if packing == Packing::Zstd { frame_table(&mut *file, on_disk).map_err(told)? } else { None };
        file.rewind().map_err(told)?;
        let kind = match packing {
            Packing::None => Kind::Plain(file),
            Packing::Gzip => {
                let r = BufReader::with_capacity(STEP / 4, Counted(file, counter.clone()));
                Kind::Flow(Box::new(MultiGzDecoder::new(r)), counter)
            }
            Packing::Zstd => match table {
                Some(table) => {
                    let mut at = (0, 0);
                    marks.push(at);
                    for f in &table {
                        at = (at.0 + f.size as u64, at.1 + f.packed as u64);
                        marks.push(at);
                    }
                    if at.0 > MOST_INSIDE {
                        return Err(too_much());
                    }
                    Kind::Frames { file, table: Arc::new(table), next: 0, ready: VecDeque::new() }
                }
                None => {
                    let mut d = zstd::stream::read::Decoder::new(Counted(file, counter.clone())).map_err(told)?;
                    // 128 MB of memory for looking back, the default of the zstd program
                    d.window_log_max(27).map_err(told)?;
                    Kind::Flow(Box::new(d), counter)
                }
            },
        };
        Ok(Self { kind, packing, on_disk, chunk: Vec::new(), at: 0, pos: 0, marks, watch: watch.clone(), most: MOST_INSIDE, base: 0 })
    }

    #[cfg(test)]
    pub fn with_most(mut self, most: u64) -> Self {
        self.most = most;
        self
    }

    /// Place in the unpacked bytes
    pub fn pos(&self) -> u64 {
        self.pos
    }

    /// Bytes between here and the end, if that is known without reading them
    pub fn left(&self) -> Option<u64> {
        match &self.kind {
            Kind::Plain(_) => Some(self.on_disk.saturating_sub(self.pos)),
            Kind::Frames { .. } => self.marks.last().map(|m| m.0.saturating_sub(self.pos)),
            Kind::Flow(..) => None,
        }
    }

    /// Fills the next chunk. False at the end.
    fn refill(&mut self) -> Result<bool, String> {
        if self.watch.stop.load(Relaxed) {
            return Err(STOPPED.into());
        }
        self.at = 0;
        self.chunk.clear();
        let begin = self.pos;
        match &mut self.kind {
            Kind::Plain(f) => {
                f.by_ref().take(STEP as u64).read_to_end(&mut self.chunk).map_err(|e| e.to_string())?;
            }
            Kind::Flow(r, taken) => {
                if self.marks.is_empty() {
                    self.marks.push((0, 0));
                }
                let read = r.by_ref().take(STEP as u64).read_to_end(&mut self.chunk);
                // What was unpacked before the damage is still good.
                if let Err(e) = read
                    && self.chunk.is_empty()
                {
                    return Err(damaged(&e.to_string()));
                }
                if begin + self.chunk.len() as u64 > self.most {
                    return Err(too_much());
                }
                self.marks.push((begin + self.chunk.len() as u64, taken.load(Relaxed).min(self.on_disk)));
            }
            Kind::Frames { file, table, next, ready } => {
                while ready.front().is_some_and(Vec::is_empty) {
                    ready.pop_front();
                }
                if ready.is_empty() && *next < table.len() {
                    let (mut size, first) = (0, *next);
                    while let Some(f) = table.get(*next).filter(|f| *next == first || size + f.size.max(f.packed) as u64 <= BATCH) {
                        size += f.size.max(f.packed) as u64;
                        *next += 1;
                    }
                    file.seek(SeekFrom::Start(self.marks[first].1)).map_err(|e| e.to_string())?;
                    let mut raw = Vec::new();
                    for f in &table[first..*next] {
                        let mut b = vec![0; f.packed as usize];
                        file.read_exact(&mut b).map_err(|e| damaged(&e.to_string()))?;
                        raw.push((b, f.size as usize));
                    }
                    let done: Result<VecDeque<_>, String> = raw
                        .into_par_iter()
                        .map(|(b, size)| match zstd::bulk::decompress(&b, size) {
                            Ok(v) if v.len() == size => Ok(v),
                            Ok(_) => Err(damaged("a part has the wrong length")),
                            Err(e) => Err(damaged(&e.to_string())),
                        })
                        .collect::<Result<Vec<_>, _>>()
                        .map(Into::into);
                    *ready = done?;
                }
                while let Some(b) = ready.pop_front() {
                    if !b.is_empty() {
                        self.chunk = b;
                        break;
                    }
                }
                if self.chunk.is_empty() && *next < table.len() {
                    // Only empty frames up to here
                    return self.refill();
                }
            }
        }
        Ok(!self.chunk.is_empty())
    }

    /// The next bytes, as many as are at hand, at most `most`. Empty at the end.
    pub fn some(&mut self, most: u64) -> Result<&[u8], String> {
        if self.at >= self.chunk.len() && most > 0 && !self.refill()? {
            return Ok(&[]);
        }
        let n = most.min((self.chunk.len() - self.at) as u64) as usize;
        let from = self.at;
        self.at += n;
        self.pos += n as u64;
        self.watch.done.store(self.base + self.disk_at(self.pos), Relaxed);
        Ok(&self.chunk[from..from + n])
    }

    /// Reads into `out` until it has `n` bytes more. Says how many it got, which is less at the end.
    pub fn read(&mut self, n: u64, out: &mut Vec<u8>) -> Result<u64, String> {
        let mut got = 0;
        while got < n {
            let b = self.some(n - got)?;
            if b.is_empty() {
                break;
            }
            got += b.len() as u64;
            out.extend_from_slice(b);
        }
        Ok(got)
    }

    /// Goes on by `n` bytes without looking at them. Says how many there were.
    pub fn skip(&mut self, n: u64) -> Result<u64, String> {
        let here = ((self.chunk.len() - self.at) as u64).min(n);
        self.at += here as usize;
        self.pos += here;
        let mut left = n - here;
        if left == 0 {
            return Ok(n);
        }
        match &mut self.kind {
            Kind::Plain(f) => {
                let jump = left.min(self.on_disk.saturating_sub(self.pos));
                f.seek(SeekFrom::Start(self.pos + jump)).map_err(|e| e.to_string())?;
                self.pos += jump;
                left -= jump;
                return Ok(n - left);
            }
            Kind::Frames { table, next, ready, .. } => {
                // `ready` holds the frames right before `next`.
                let mut first = *next - ready.len();
                while let Some(f) = table.get(first).filter(|f| f.size as u64 <= left) {
                    left -= f.size as u64;
                    self.pos += f.size as u64;
                    if ready.pop_front().is_none() {
                        *next += 1;
                    }
                    first += 1;
                }
            }
            Kind::Flow(..) => {}
        }
        while left > 0 {
            let got = self.some(left)?.len() as u64;
            if got == 0 {
                break;
            }
            left -= got;
        }
        Ok(n - left)
    }

    /// Where on the disk these unpacked bytes are. Between two marks it is an estimate.
    fn disk_at(&self, pos: u64) -> u64 {
        if self.packing == Packing::None { pos } else { place(&self.marks, pos) as u64 }
    }

    /// Takes the pairs of places that were found on the way.
    pub fn into_marks(self) -> Vec<(u64, u64)> {
        self.marks
    }
}

/// Where on the disk a place in the unpacked bytes is, on a straight line between the marks.
pub fn place(marks: &[(u64, u64)], pos: u64) -> f64 {
    let i = marks.partition_point(|m| m.0 <= pos);
    match (i.checked_sub(1).and_then(|i| marks.get(i)), marks.get(i)) {
        (Some(a), Some(b)) if b.0 > a.0 => a.1 as f64 + (b.1.saturating_sub(a.1)) as f64 * (pos - a.0) as f64 / (b.0 - a.0) as f64,
        (Some(a), _) => a.1 as f64,
        _ => 0.0,
    }
}

fn damaged(why: &str) -> String {
    format!("the compressed data is damaged ({why})")
}

fn too_much() -> String {
    format!("it unpacks to more than {} GB, so it was not read", MOST_INSIDE >> 30)
}

/// How large the file would be if Blender saved it compressed. This really compresses it, the way
/// Blender does: Zstandard, level 3, frames of one megabyte.
pub fn compressed_size(path: &Path, watch: &Arc<Watch>) -> Result<u64, String> {
    let mut s = Source::open(&path.into(), watch)?;
    watch.total.store(s.on_disk, Relaxed);
    let (mut size, mut frames, mut end) = (17, 0, false);
    while !end {
        let mut parts = Vec::new();
        while parts.len() < 32 && !end {
            let mut b = Vec::with_capacity(STEP);
            end = s.read(STEP as u64, &mut b)? < STEP as u64;
            if !b.is_empty() {
                parts.push(b);
            }
        }
        frames += parts.len() as u64;
        let sizes: Result<Vec<u64>, String> = parts.par_iter().map(|b| zstd::bulk::compress(b, 3).map(|c| c.len() as u64).map_err(|e| e.to_string())).collect();
        size += sizes?.iter().sum::<u64>();
    }
    Ok(size + 8 * frames)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    /// Compressed the way Blender does it.
    fn frames(data: &[u8], step: usize) -> Vec<u8> {
        let (mut out, mut table) = (Vec::new(), Vec::new());
        for c in data.chunks(step) {
            let z = zstd::bulk::compress(c, 3).unwrap();
            table.extend((z.len() as u32).to_le_bytes());
            table.extend((c.len() as u32).to_le_bytes());
            out.extend(z);
        }
        let count = data.chunks(step).count() as u32;
        out.extend(0x184D_2A5Eu32.to_le_bytes());
        out.extend((table.len() as u32 + 9).to_le_bytes());
        out.extend(table);
        out.extend(count.to_le_bytes());
        out.push(0);
        out.extend(0x8F92_EAB1u32.to_le_bytes());
        out
    }

    fn gzip(data: &[u8]) -> Vec<u8> {
        let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        e.write_all(data).unwrap();
        e.finish().unwrap()
    }

    fn data(n: usize) -> Vec<u8> {
        (0..n).map(|i| ((i * i) >> 7) as u8).collect()
    }

    #[test]
    fn all_kinds_give_the_same_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let want = data(3_500_000);
        let all = [("plain", want.clone()), ("gzip", gzip(&want)), ("frames", frames(&want, 100_000)), ("flow", zstd::bulk::compress(&want, 3).unwrap())];
        for (name, bytes) in all {
            let f = dir.path().join(name);
            std::fs::write(&f, bytes).unwrap();
            let mut s = Source::open(&f.as_path().into(), &Arc::default()).unwrap();
            let mut got = Vec::new();
            // Small and large steps, over the borders of frames
            for (i, n) in [5, 70_000, 1, 250_000, 1_200_000, 33].into_iter().cycle().enumerate() {
                let at = s.pos() as usize;
                let have = if i % 2 == 0 {
                    got.clear();
                    let have = s.read(n, &mut got).unwrap();
                    assert_eq!(got, want[at..at + have as usize], "{name}");
                    have
                } else {
                    s.skip(n).unwrap()
                };
                assert_eq!(have, n.min((want.len() - at) as u64), "{name}");
                if have < n {
                    break;
                }
            }
            assert_eq!(s.pos() as usize, want.len());
            assert!(s.some(1).unwrap().is_empty());
        }
    }

    #[test]
    fn a_bomb_is_stopped() {
        let dir = tempfile::tempdir().unwrap();
        for (name, bytes) in [("gz", gzip(&vec![0; 40 << 20])), ("zst", zstd::bulk::compress(&vec![0; 40 << 20], 3).unwrap())] {
            let f = dir.path().join(name);
            std::fs::write(&f, bytes).unwrap();
            let mut s = Source::open(&f.as_path().into(), &Arc::default()).unwrap().with_most(10 << 20);
            assert!(s.skip(40 << 20).unwrap_err().contains("unpacks to more"));
        }
        // A table that claims more than is allowed is not even begun.
        let mut out = Vec::new();
        let count = (MOST_INSIDE / LARGEST_FRAME as u64 + 1) as u32;
        let z = zstd::bulk::compress(b"x", 3).unwrap();
        let mut table = Vec::new();
        for _ in 0..count {
            out.extend(&z);
            table.extend((z.len() as u32).to_le_bytes());
            table.extend(LARGEST_FRAME.to_le_bytes());
        }
        out.extend(0x184D_2A5Eu32.to_le_bytes());
        out.extend((table.len() as u32 + 9).to_le_bytes());
        out.extend(table);
        out.extend(count.to_le_bytes());
        out.push(0);
        out.extend(0x8F92_EAB1u32.to_le_bytes());
        let f = dir.path().join("table");
        std::fs::write(&f, out).unwrap();
        assert!(Source::open(&f.as_path().into(), &Arc::default()).err().unwrap().contains("unpacks to more"));
    }

    #[test]
    fn a_wrong_table_or_a_damaged_frame_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let good = frames(&data(300_000), 100_000);
        let mut bad = good.clone();
        // The first part in the frame, right behind its header, gets a kind that does not exist.
        bad[9] |= 6;
        let f = dir.path().join("a");
        std::fs::write(&f, bad).unwrap();
        let mut s = Source::open(&f.as_path().into(), &Arc::default()).unwrap();
        assert!(s.read(300_000, &mut Vec::new()).unwrap_err().contains("damaged"));
        // Without its end the table is gone, but the frames in front can be read.
        std::fs::write(&f, &good[..good.len() - 12]).unwrap();
        let mut s = Source::open(&f.as_path().into(), &Arc::default()).unwrap();
        assert_eq!(s.skip(300_000).unwrap(), 300_000);
    }

    #[test]
    fn places_lie_between_the_marks() {
        let m = [(0, 0), (100, 10), (200, 90)];
        assert_eq!([0, 50, 100, 150, 200, 900].map(|p| place(&m, p)), [0.0, 5.0, 10.0, 50.0, 90.0, 90.0]);
    }

    #[test]
    fn the_compressed_size_is_measured() {
        let dir = tempfile::tempdir().unwrap();
        let (want, f) = (data(3_300_000), dir.path().join("a"));
        std::fs::write(&f, &want).unwrap();
        assert_eq!(compressed_size(&f, &Arc::default()).unwrap(), frames(&want, STEP).len() as u64);
    }
}
