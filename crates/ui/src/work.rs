//! Files are read in a thread of their own, one after the other. The window only asks and listens,
//! so it never waits.

use blendweigh_engine::source::STOPPED;
use blendweigh_engine::weigh::bytes_at;
use blendweigh_engine::{Input, Report, Watch, compressed_size, folder, weigh_input};
use egui::{Color32, ColorImage, Context};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{Receiver, Sender, channel};

pub enum Ask {
    /// The number is the tab it is for.
    Open(u64, PathBuf, Input),
    Folder(PathBuf),
    /// A packed picture: tab, item, where it is and how long
    Picture(u64, usize, Input, u64, u64),
    /// How large the file would be with compression
    Measure(u64, PathBuf),
}

pub struct Folder {
    pub path: PathBuf,
    pub files: folder::Weighed,
    pub backups: Vec<(PathBuf, u64)>,
}

pub enum Tell {
    Open(u64, Result<Report, String>),
    Folder(Result<Folder, String>),
    Picture(u64, usize, Result<ColorImage, String>),
    Measure(u64, Result<u64, String>),
}

pub struct Worker {
    send: Sender<(Ask, Arc<Watch>)>,
    get: Receiver<Tell>,
    /// What is being done and what waits, with a word for the screen
    pub jobs: Vec<(String, Arc<Watch>)>,
}

/// Long side of a picture on the screen
const VIEW: u32 = 640;
/// Larger packed files are not opened for a look
const LARGEST: u64 = 256 << 20;

fn picture(input: &Input, at: u64, len: u64) -> Result<ColorImage, String> {
    if len > LARGEST {
        return Err("too large for a look".into());
    }
    let bytes = bytes_at(input, at, len)?;
    let mut r = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().map_err(|e| e.to_string())?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(32_768);
    limits.max_image_height = Some(32_768);
    limits.max_alloc = Some(1 << 30);
    r.limits(limits);
    let small = r.decode().map_err(|e| e.to_string())?.thumbnail(VIEW, VIEW).into_rgba8();
    let size = [small.width() as usize, small.height() as usize];
    Ok(ColorImage::new(size, small.pixels().map(|p| Color32::from_rgba_unmultiplied(p[0], p[1], p[2], p[3])).collect()))
}

fn work(a: Ask, watch: &Arc<Watch>) -> Tell {
    match a {
        Ask::Open(n, path, input) => Tell::Open(n, weigh_input(&path, &input, watch)),
        Ask::Folder(path) => {
            let found = folder::find(&path);
            Tell::Folder(folder::weigh_all(&found.files, watch).map(|files| Folder { path, files, backups: found.backups }))
        }
        Ask::Picture(n, item, input, at, len) => Tell::Picture(n, item, picture(&input, at, len)),
        Ask::Measure(n, path) => Tell::Measure(n, compressed_size(&path, watch)),
    }
}

impl Worker {
    pub fn new(ctx: &Context) -> Self {
        let (send, asks) = channel::<(Ask, Arc<Watch>)>();
        let (tell, get) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            while let Ok((ask, watch)) = asks.recv() {
                let answer = if watch.stop.load(Relaxed) { stopped(ask) } else { work(ask, &watch) };
                if tell.send(answer).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
        });
        Self { send, get, jobs: Vec::new() }
    }

    pub fn ask(&mut self, a: Ask) {
        let name = |p: &PathBuf| p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned());
        let word = match &a {
            Ask::Open(_, p, _) => format!("Reading {}", name(p)),
            Ask::Folder(p) => format!("Reading the files in {}", name(p)),
            Ask::Picture(..) => "Unpacking a picture".into(),
            Ask::Measure(_, p) => format!("Compressing {} in memory to measure it", name(p)),
        };
        let watch = Arc::new(Watch::default());
        if self.send.send((a, watch.clone())).is_ok() {
            self.jobs.push((word, watch));
        }
    }

    pub fn hear(&mut self) -> Option<Tell> {
        let t = self.get.try_recv().ok()?;
        self.jobs.remove(0);
        Some(t)
    }

    /// Stops everything that is still to be done.
    pub fn stop(&self) {
        self.jobs.iter().for_each(|j| j.1.stop.store(true, Relaxed));
    }
}

fn stopped(a: Ask) -> Tell {
    let e = STOPPED.to_string();
    match a {
        Ask::Open(n, ..) => Tell::Open(n, Err(e)),
        Ask::Folder(_) => Tell::Folder(Err(e)),
        Ask::Picture(n, i, ..) => Tell::Picture(n, i, Err(e)),
        Ask::Measure(n, _) => Tell::Measure(n, Err(e)),
    }
}
