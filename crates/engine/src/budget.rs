//! `blendweigh.toml`: how large a file may get, with exceptions for some files.

use crate::text;
use crate::weigh::{Item, Report};
use globset::{GlobBuilder, GlobSet, GlobSetBuilder};
use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize};
use std::path::{Component, Path, PathBuf};

pub const FILE_NAME: &str = "blendweigh.toml";

pub const STARTER: &str = r#"# How large .blend files may get. Checked by `bweigh check`.
# Sizes: "500 KB", "5 MB", "64 MiB". Remove a line to drop that limit.

[budget]
max_file_size = "100 MB"   # on disk, as Git and other people see it
max_unused = "1 MB"        # data that no scene needs, before compression
max_missing = 0            # linked files that are not there
# max_inside = "500 MB"    # everything in the file, before compression
# max_item = "50 MB"       # the largest single item, before compression
# max_packed = "20 MB"     # packed pictures, sounds and fonts together
# max_image = 4096         # longest side of a picture in pixels
# max_vertices = 500_000   # of one mesh

# Later overrides win. "off" lifts a limit.
# [[override]]
# files = ["characters/**"]  # relative to this file
# max_file_size = "300 MB"
"#;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Limit {
    Off,
    Max(u64),
}

fn read<'de, D: Deserializer<'de>>(d: D, sizes: bool) -> Result<Option<Limit>, D::Error> {
    let want = if sizes { "a size such as \"5 MB\", a number of bytes, or \"off\"" } else { "a whole number, or \"off\"" };
    let bad = || D::Error::custom(format!("expected {want}"));
    let n = match toml::Value::deserialize(d)? {
        toml::Value::Integer(n) => u64::try_from(n).map_err(|_| bad())?,
        toml::Value::String(s) if s == "off" => return Ok(Some(Limit::Off)),
        toml::Value::String(s) if sizes => text::parse_size(&s).ok_or_else(bad)?,
        _ => return Err(bad()),
    };
    Ok(Some(Limit::Max(n)))
}

fn size<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Limit>, D::Error> {
    read(d, true)
}

fn number<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Limit>, D::Error> {
    read(d, false)
}

macro_rules! limits {
    ($($name:ident $how:literal $what:literal,)*) => {
        /// A misspelled name must be an error: a limit that is silently ignored looks like one that is met.
        #[derive(Clone, Debug, Default, Deserialize)]
        #[serde(default, deny_unknown_fields)]
        pub struct Budget {
            $(#[serde(deserialize_with = $how)] pub $name: Option<Limit>,)*
        }

        impl Budget {
            fn apply(&mut self, over: &Budget) {
                $(if over.$name.is_some() { self.$name = over.$name; })*
            }

            fn all(&self) -> Vec<(&'static str, Option<Limit>, bool, &'static str)> {
                vec![$((stringify!($name), self.$name, $how == "size", $what),)*]
            }
        }
    };
}

limits! {
    max_file_size "size" "The file on disk",
    max_inside "size" "Everything before compression",
    max_item "size" "The largest item",
    max_unused "size" "Data that no scene needs",
    max_packed "size" "Packed files together",
    max_image "number" "The longest side of a picture",
    max_vertices "number" "Vertices of one mesh",
    max_missing "number" "Missing files",
}

/// A limit that is passed
#[derive(Clone, Debug, Serialize)]
pub struct Over {
    pub limit: &'static str,
    pub is: u64,
    pub allowed: u64,
    /// The numbers are bytes
    pub bytes: bool,
    #[serde(skip)]
    pub what: &'static str,
    /// The items to look at first
    pub worst: Vec<String>,
}

impl Over {
    pub fn say(&self) -> String {
        let n = |n| if self.bytes { text::size(n) } else { text::count(n) };
        let worst = if self.worst.is_empty() { String::new() } else { format!(" ({})", self.worst.join(", ")) };
        format!("{}: {}, allowed {}{worst}", self.what, n(self.is), n(self.allowed))
    }
}

impl Budget {
    pub fn check(&self, r: &Report) -> Vec<Over> {
        // The largest items by some measure, those above `limit` if it is one for each item
        let top = |of: &dyn Fn(&Item) -> u64, limit: u64| {
            let mut v: Vec<_> = r.items.iter().map(|i| (of(i), i)).filter(|(n, _)| *n > limit).collect();
            v.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)));
            v
        };
        let largest = |of: &dyn Fn(&Item) -> u64| r.items.iter().map(of).max().unwrap_or(0);
        let packed = |i: &Item| i.packed.iter().map(|p| p.bytes).sum::<u64>();
        let spare = |i: &Item| if i.is_spare() { i.bytes } else { 0 };
        let own = |i: &Item| if i.kind == crate::kinds::Kind::File { 0 } else { i.bytes };
        let side = |i: &Item| if i.kind.is("IM") { i.number("width").max(i.number("height")) } else { 0 };
        let vertices = |i: &Item| if i.kind.is("ME") { i.number("vertices") } else { 0 };
        let mut out = Vec::new();
        for (limit, max, bytes, what) in self.all() {
            let Some(Limit::Max(allowed)) = max else { continue };
            let (is, worst) = match limit {
                "max_file_size" => (r.on_disk, top(&own, 0)),
                "max_inside" => (r.inside, top(&own, 0)),
                "max_item" => (largest(&own), top(&own, allowed)),
                "max_unused" => (r.spare(), top(&spare, 0)),
                "max_packed" => (r.items.iter().map(packed).sum(), top(&packed, 0)),
                "max_image" => (largest(&side), top(&side, allowed)),
                "max_vertices" => (largest(&vertices), top(&vertices, allowed)),
                _ => (r.missing().count() as u64, Vec::new()),
            };
            if is <= allowed {
                continue;
            }
            let mut names: Vec<String> = worst.iter().take(3).map(|(_, i)| format!("{} {:?}", i.kind.name(), i.name)).collect();
            if limit == "max_missing" {
                names = r.missing().take(3).map(|(_, l)| l.path.clone()).collect();
            }
            out.push(Over { limit, is, allowed, bytes, what, worst: names });
        }
        out
    }
}

struct Override {
    files: GlobSet,
    label: String,
    budget: Budget,
}

pub struct Config {
    base: Budget,
    overrides: Vec<Override>,
    /// The globs are relative to this folder.
    folder: PathBuf,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
    #[serde(default)]
    budget: Budget,
    #[serde(default, rename = "override")]
    overrides: Vec<toml::Table>,
}

/// Without `.` and `..`, which globs cannot deal with. Asks nothing of the disk.
fn plain(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in std::path::absolute(p).unwrap_or_else(|_| p.into()).components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            c => out.push(c),
        }
    }
    out
}

impl Config {
    /// The file in this folder or in the nearest one above it
    pub fn look(from: &Path) -> Option<PathBuf> {
        plain(from).ancestors().map(|f| f.join(FILE_NAME)).find(|f| f.is_file())
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::parse(&text, plain(path).parent().unwrap_or(Path::new(""))).map_err(|e| format!("{}: {e}", path.display()))
    }

    pub fn parse(text: &str, folder: &Path) -> Result<Self, String> {
        let raw: Raw = toml::from_str(text).map_err(|e| e.to_string().trim_end().to_string())?;
        let mut overrides = Vec::new();
        for (n, mut t) in raw.overrides.into_iter().enumerate() {
            let place = |e: String| format!("override {}: {}", n + 1, e.trim_end());
            let globs = t.remove("files").ok_or_else(|| place("`files` is missing".into()))?;
            let globs: Vec<String> = globs.try_into().map_err(|_| place("`files` has to be a list of texts".into()))?;
            let mut set = GlobSetBuilder::new();
            for g in &globs {
                set.add(GlobBuilder::new(g).literal_separator(true).case_insensitive(cfg!(windows)).build().map_err(|e| place(e.to_string()))?);
            }
            let files = set.build().map_err(|e| place(e.to_string()))?;
            let budget = toml::Value::Table(t).try_into().map_err(|e: toml::de::Error| place(e.to_string()))?;
            overrides.push(Override { files, label: globs.join(", "), budget });
        }
        Ok(Self { base: raw.budget, overrides, folder: folder.into() })
    }

    /// The limits for one file, and the numbers of the overrides that were used
    pub fn budget_for(&self, file: &Path) -> (Budget, Vec<usize>) {
        let file = plain(file);
        let mut out = (self.base.clone(), Vec::new());
        if let Ok(inside) = file.strip_prefix(&self.folder) {
            for (n, o) in self.overrides.iter().enumerate().filter(|(_, o)| o.files.is_match(inside)) {
                out.0.apply(&o.budget);
                out.1.push(n);
            }
        }
        out
    }

    /// Overrides that no file has used. Most likely a typing mistake.
    pub fn idle(&self, used: &[usize]) -> Vec<&str> {
        self.overrides.iter().enumerate().filter(|(n, _)| !used.contains(n)).map(|(_, o)| o.label.as_str()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(t: &str) -> Result<Config, String> {
        Config::parse(t, &plain(Path::new("/work")))
    }

    #[test]
    fn overrides_win_in_their_order() {
        let c = parse(
            "[budget]\nmax_file_size = '5 MB'\nmax_missing = 0\n[[override]]\nfiles = ['big/**']\nmax_file_size = '1 GB'\nmax_missing = 'off'\n[[override]]\nfiles = ['big/one.blend']\nmax_file_size = 7",
        )
        .unwrap();
        let size = |f: &str| c.budget_for(Path::new(f)).0.max_file_size;
        assert_eq!(size("/work/a.blend"), Some(Limit::Max(5_000_000)));
        assert_eq!(size("/work/big/x/../b.blend"), Some(Limit::Max(1_000_000_000)));
        assert_eq!(size("/work/big/one.blend"), Some(Limit::Max(7)));
        assert_eq!(size("/other/big/one.blend"), Some(Limit::Max(5_000_000)));
        assert_eq!(c.budget_for(Path::new("/work/big/b.blend")).0.max_missing, Some(Limit::Off));
        assert_eq!(c.idle(&[0]), ["big/one.blend"]);
    }

    #[test]
    fn mistakes_are_said() {
        for (t, want) in [
            ("[budget]\nmax_flie_size = 3", "max_flie_size"),
            ("[budget]\nmax_file_size = 'much'", "a size such as"),
            ("[budget]\nmax_image = '4 MB'", "a whole number"),
            ("[budget]\nmax_image = -1", "a whole number"),
            ("[[override]]\nmax_image = 1", "`files` is missing"),
            ("[[override]]\nfiles = ['a']\nmax_imag = 1", "max_imag"),
            ("[[override]]\nfiles = ['[']", "override 1"),
            ("[budgets]", "budgets"),
        ] {
            let e = parse(t).err().unwrap();
            assert!(e.contains(want), "{t}: {e}");
        }
    }

    #[test]
    fn the_starter_can_be_read() {
        let b = parse(STARTER).unwrap().base;
        assert_eq!((b.max_file_size, b.max_missing), (Some(Limit::Max(100_000_000)), Some(Limit::Max(0))));
        // Also with all lines switched on
        let all: String = STARTER
            .lines()
            .map(|l| l.strip_prefix("# ").filter(|l| l.starts_with("max") || l.starts_with('[') || l.starts_with("files")).unwrap_or(l).to_string() + "\n")
            .collect();
        assert!(parse(&all).unwrap().base.max_vertices.is_some());
    }
}
