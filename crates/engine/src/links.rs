//! Whether the files that a .blend file points to are there. Nothing is opened, only looked for.

use crate::weigh::{Found, Linked, Report};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// The place that a path of Blender means, seen from the folder of the file. `None` for a place on
/// another computer.
pub fn resolve(path: &str, folder: &Path) -> Option<PathBuf> {
    let slashed = path.replace('\\', "/");
    if path.starts_with("\\\\") {
        return None;
    }
    if let Some(rest) = slashed.strip_prefix("//") {
        // More slashes would lead to another computer again.
        return Some(folder.join(rest.trim_start_matches('/')));
    }
    if cfg!(windows) { Some(PathBuf::from(path)).filter(|p| !p.starts_with("//")) } else { Some(PathBuf::from(slashed)) }
}

fn on_network(p: &Path) -> bool {
    #[cfg(windows)]
    if let Some(std::path::Component::Prefix(p)) = p.components().next() {
        use std::path::Prefix::*;
        return !matches!(p.kind(), Disk(_) | VerbatimDisk(_));
    }
    let _ = p;
    false
}

/// Whether a file name fits a pattern in which `#` is a digit.
fn fits(name: &str, before: &str, after: &str) -> bool {
    name.len() > before.len() + after.len()
        && name.starts_with(before)
        && name.ends_with(after)
        && name[before.len()..name.len() - after.len()].bytes().all(|c| c.is_ascii_digit() || matches!(c, b'_' | b'-' | b'u' | b'v'))
}

#[derive(Default)]
struct Looked(HashMap<PathBuf, Vec<String>>);

impl Looked {
    fn names(&mut self, folder: &Path) -> &[String] {
        self.0.entry(folder.to_path_buf()).or_insert_with(|| {
            let all = std::fs::read_dir(folder).into_iter().flatten().flatten().take(200_000);
            all.map(|e| e.file_name().to_string_lossy().to_lowercase()).collect()
        })
    }

    fn any(&mut self, p: &Path, before: &str, after: &str) -> bool {
        let Some(folder) = p.parent() else { return false };
        let (before, after) = (before.to_lowercase(), after.to_lowercase());
        self.names(folder).iter().any(|n| fits(n, &before, &after))
    }
}

pub fn check(r: &mut Report) {
    let folder = r.path.parent().map(Path::to_path_buf).unwrap_or_default();
    let mut looked = Looked::default();
    for l in r.items.iter_mut().flat_map(|i| &mut i.links) {
        let Some(p) = resolve(&l.path, &folder).filter(|p| !on_network(p) || on_network(&folder)) else {
            l.found = Found::Network;
            continue;
        };
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let there = match l.what {
            Linked::File => p.is_file(),
            Linked::Folder => p.is_dir(),
            Linked::Tiles => {
                let mark = ["<UDIM>", "<UVTILE>"].into_iter().find(|m| name.contains(m));
                match mark.and_then(|m| name.split_once(m)) {
                    Some((a, b)) => looked.any(&p, a, b),
                    None => p.is_file(),
                }
            }
            Linked::Sequence => {
                // The number of the frame is the last one in the name.
                let digits = |c: char| c.is_ascii_digit() || c == '#';
                let end = name.rfind(digits).map(|i| i + 1);
                let begin = end.map(|e| name[..e].trim_end_matches(digits).len());
                p.is_file() || begin.zip(end).is_some_and(|(b, e)| looked.any(&p, &name[..b], &name[e..]))
            }
        };
        l.found = if there { Found::Yes } else { Found::Missing };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_start_at_the_folder_of_the_file() {
        let f = Path::new("base");
        assert_eq!(resolve("//tex\\wood.png", f), Some(f.join("tex/wood.png")));
        assert_eq!(resolve("//../a.png", f), Some(f.join("../a.png")));
        assert_eq!(resolve("//\\server\\share\\a.png", f), Some(f.join("server/share/a.png")));
        assert_eq!(resolve("\\\\server\\share\\a.png", f), None);
    }

    #[test]
    fn numbers_fit_a_row() {
        assert!(fits("wood.1001.png", "wood.", ".png") && fits("a_u1_v1.png", "a_", ".png"));
        assert!(!fits("wood.big.png", "wood.", ".png") && !fits("wood..png", "wood.", ".png"));
    }
}
