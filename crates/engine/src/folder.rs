//! All .blend files of a folder at once.

use crate::source::{STOPPED, Watch};
use crate::weigh::{Report, weigh_watched};
use rayon::prelude::*;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use walkdir::WalkDir;

/// The .blend files that were found, and the copies that Blender keeps of earlier versions
#[derive(Clone, Debug, Default)]
pub struct Found {
    pub files: Vec<PathBuf>,
    /// `.blend1` and so on, with their sizes
    pub backups: Vec<(PathBuf, u64)>,
}

fn is_backup(name: &str) -> bool {
    name.rsplit_once(".blend").is_some_and(|(_, n)| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()))
}

/// Looks through a folder and the folders in it. Hidden folders and links to folders are left out.
pub fn find(folder: &Path) -> Found {
    let mut out = Found::default();
    let shown = |e: &walkdir::DirEntry| e.depth() == 0 || !e.file_type().is_dir() || !e.file_name().to_string_lossy().starts_with('.');
    for e in WalkDir::new(folder).sort_by_file_name().into_iter().filter_entry(shown).flatten().filter(|e| e.file_type().is_file()) {
        let name = e.file_name().to_string_lossy().to_lowercase();
        if name.ends_with(".blend") {
            out.files.push(e.into_path());
        } else if is_backup(&name) {
            let size = e.metadata().map_or(0, |m| m.len());
            out.backups.push((e.into_path(), size));
        }
    }
    out
}

pub type Weighed = Vec<(PathBuf, Result<Report, String>)>;

/// Reads the files, a few at a time so that the disk and the memory are not flooded. The largest first.
pub fn weigh_all(files: &[PathBuf], watch: &Arc<Watch>) -> Result<Weighed, String> {
    let size = |p: &PathBuf| std::fs::metadata(p).map_or(0, |m| m.len());
    let sizes: Vec<u64> = files.iter().map(size).collect();
    watch.total.store(sizes.iter().sum::<u64>().max(1), Relaxed);
    let mut order: Vec<usize> = (0..files.len()).collect();
    order.sort_by_key(|i| std::cmp::Reverse(sizes[*i]));
    let mut out: Vec<Option<Result<Report, String>>> = files.iter().map(|_| None).collect();
    for some in order.chunks(4) {
        if watch.stop.load(Relaxed) {
            return Err(STOPPED.into());
        }
        let one = |i: &usize| {
            // Every file has its own progress, only whole files count here.
            let own = Arc::new(Watch::default());
            let r = weigh_watched(&files[*i], &own).map(|mut r| {
                r.preview = None;
                r
            });
            watch.done.fetch_add(sizes[*i], Relaxed);
            (*i, r)
        };
        for (i, r) in some.par_iter().map(one).collect::<Vec<_>>() {
            out[i] = Some(r);
        }
    }
    Ok(files.iter().cloned().zip(out.into_iter().flatten()).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_and_backups_are_told_apart() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("a/b")).unwrap();
        std::fs::create_dir_all(dir.path().join(".hidden")).unwrap();
        for f in ["x.blend", "a/y.BLEND", "a/b/z.blend1", "a/b/z.blend12", "a/w.blended", ".hidden/q.blend", "n.txt"] {
            std::fs::write(dir.path().join(f), "abc").unwrap();
        }
        let f = find(dir.path());
        assert_eq!((f.files.len(), f.backups.len()), (2, 2));
        assert_eq!(f.backups[0].1, 3);
        let r = weigh_all(&f.files, &Arc::default()).unwrap();
        assert!(r.len() == 2 && r.iter().all(|(_, r)| r.is_err()));
    }
}
