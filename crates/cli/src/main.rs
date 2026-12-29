//! Blendweigh without a window, for terminals and CI.

mod json;
mod print;

use blendweigh_engine::budget::{self, Config, Over};
use blendweigh_engine::diff::{What, compare};
use blendweigh_engine::kinds::Kind;
use blendweigh_engine::{Report, Watch, compressed_size, folder, text, weigh};
use clap::{Args, Parser, Subcommand, ValueEnum};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

/// Shows what makes a .blend file big. Needs no Blender and never changes a file.
#[derive(Parser)]
#[command(
    name = "bweigh",
    bin_name = "bweigh",
    version,
    after_help = "Exit codes:\n  0  fine\n  1  a budget is exceeded, or the file grew more than allowed\n  2  wrong use, or a file that cannot be read"
)]
struct Cli {
    #[command(subcommand)]
    what: Do,
}

#[derive(Subcommand)]
enum Do {
    /// Show what is in a file, the largest first, and how to make it smaller
    Inspect(Inspect),
    /// Compare two versions of a file, the biggest change first
    Diff(Diff),
    /// Show all .blend files of a folder, and the linked files that are missing
    Folder {
        /// Folders inside it are searched too
        #[arg(default_value = ".")]
        folder: PathBuf,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Check files and folders against the limits in blendweigh.toml
    Check(Check),
    /// Write a blendweigh.toml to begin with
    Init {
        /// Where to put it
        #[arg(default_value = ".")]
        folder: PathBuf,
    },
}

#[derive(Args)]
struct Inspect {
    /// A .blend file
    file: PathBuf,
    /// Show one item with everything in it, by its name
    #[arg(long, value_name = "NAME")]
    item: Option<String>,
    /// How many items to list
    #[arg(long, default_value_t = 15, value_name = "NUMBER")]
    top: usize,
    /// List all items
    #[arg(long)]
    all: bool,
    /// Only one type, like mesh or image
    #[arg(long = "type", value_name = "TYPE")]
    kind: Option<String>,
    /// Only items with this in their name
    #[arg(long, value_name = "TEXT")]
    search: Option<String>,
    /// Only items that no scene needs
    #[arg(long)]
    unused: bool,
    /// The order of the list
    #[arg(long, value_enum, default_value = "size")]
    sort: Sort,
    /// Also measure how large the file would be with Blender's compression
    #[arg(long)]
    compressed: bool,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Clone, Copy, ValueEnum)]
enum Sort {
    Size,
    Name,
    Type,
}

#[derive(Args)]
struct Diff {
    /// The file as it was
    old: PathBuf,
    /// The file as it is now
    new: PathBuf,
    /// How many changes to list
    #[arg(long, default_value_t = 20, value_name = "NUMBER")]
    top: usize,
    /// List all changes
    #[arg(long)]
    all: bool,
    /// Exit with 1 if the file on disk, or its contents before compression, grew by more percent
    #[arg(long, value_name = "PERCENT")]
    max_growth: Option<f64>,
    /// Print JSON
    #[arg(long, conflicts_with = "markdown")]
    json: bool,
    /// Print a table for a pull request
    #[arg(long)]
    markdown: bool,
}

#[derive(Args)]
struct Check {
    /// Files and folders
    #[arg(default_value = ".")]
    paths: Vec<PathBuf>,
    /// The file with the limits. Without it: blendweigh.toml in this folder or the nearest one above
    #[arg(long, value_name = "FILE")]
    config: Option<PathBuf>,
    /// Print JSON
    #[arg(long, conflicts_with = "github")]
    json: bool,
    /// Print notes that GitHub shows at the files of a pull request
    #[arg(long)]
    github: bool,
}

fn open(p: &Path) -> Result<Report, String> {
    weigh(p).map_err(|e| format!("{}: {e}", p.display()))
}

/// Prints, and does not mind when nobody reads on, as in `bweigh ... | head`.
fn out(text: &str) {
    use std::io::Write as _;
    let mut o = std::io::stdout().lock();
    let _ = o.write_all(text.as_bytes()).and_then(|()| o.write_all(if text.ends_with('\n') { b"" } else { b"\n" }));
}

fn out_json(v: &Value) {
    out(&serde_json::to_string_pretty(v).expect("plain values"));
}

fn inspect(a: &Inspect) -> Result<bool, String> {
    let r = open(&a.file)?;
    let compressed = if a.compressed { Some(compressed_size(&a.file, &Arc::default())?) } else { None };
    if let Some(name) = &a.item {
        let found: Vec<usize> =
            r.by_size().into_iter().filter(|i| r.items[*i].name == *name && a.kind.as_ref().is_none_or(|k| is_kind(r.items[*i].kind, k))).collect();
        if found.is_empty() {
            return Err(format!("nothing in {} is called {name:?}", a.file.display()));
        }
        if a.json {
            out_json(&found.iter().map(|i| json::item(&r, *i)).collect());
        } else {
            out(&found.iter().map(|i| print::item(&r, *i)).collect::<Vec<_>>().join("\n"));
        }
        return Ok(true);
    }
    if let Some(k) = &a.kind
        && !r.items.iter().any(|i| is_kind(i.kind, k))
    {
        let mut all: Vec<_> = r.items.iter().map(|i| i.kind.name().to_lowercase()).collect();
        all.sort();
        all.dedup();
        return Err(format!("there is no {k:?} in this file. It has: {}", all.join(", ")));
    }
    let search = a.search.as_ref().map(|s| s.to_lowercase());
    let mut list = r.by_size();
    list.retain(|i| {
        let i = &r.items[*i];
        a.kind.as_ref().is_none_or(|k| is_kind(i.kind, k)) && search.as_ref().is_none_or(|s| i.name.to_lowercase().contains(s)) && (!a.unused || i.is_spare())
    });
    match a.sort {
        Sort::Size => {}
        Sort::Name => list.sort_by_key(|i| r.items[*i].name.to_lowercase()),
        Sort::Type => list.sort_by_key(|i| r.items[*i].kind.name()),
    }
    if a.json {
        let mut v = json::report(&r, &list);
        if let Some(c) = compressed {
            v["compressed"] = json!(c);
        }
        out_json(&v);
    } else {
        let whole = list.len() == r.items.len();
        out(&print::report(&r, &list, if a.all { usize::MAX } else { a.top }, whole, compressed));
    }
    Ok(true)
}

fn is_kind(k: Kind, text: &str) -> bool {
    [k.code(), k.name(), k.plural()].iter().any(|n| n.eq_ignore_ascii_case(text))
}

fn growth(a: u64, b: u64) -> f64 {
    if a == 0 { 0.0 } else { 100.0 * (b as f64 / a as f64 - 1.0) }
}

fn diff(a: &Diff) -> Result<bool, String> {
    if a.max_growth.is_some_and(|g| !g.is_finite() || g < 0.0) {
        return Err("--max-growth has to be 0 or more".into());
    }
    let (x, y) = std::thread::scope(|s| {
        let x = s.spawn(|| open(&a.old));
        let y = open(&a.new);
        (x.join().expect("no panics while reading"), y)
    });
    let (x, y) = (x?, y?);
    let all = compare(&x, &y);
    let changed: Vec<_> = all.iter().filter(|c| c.what != What::Same).collect();
    let more = [growth(x.on_disk, y.on_disk), growth(x.inside, y.inside)];
    let fine = a.max_growth.is_none_or(|g| more.iter().all(|m| *m <= g));
    if a.json {
        out_json(&json!({
            "old": json::head(&x),
            "new": json::head(&y),
            "growth_on_disk_percent": more[0],
            "growth_inside_percent": more[1],
            "ok": fine,
            "changes": changed.iter().map(|c| json::change(c)).collect::<Vec<_>>(),
        }));
    } else {
        out(&print::diff(&x, &y, &changed, if a.all { usize::MAX } else { a.top }, a.markdown));
        if let Some(g) = a.max_growth.filter(|_| !fine) {
            eprintln!("bweigh: grew more than the allowed {g} % (on disk {:+.1} %, before compression {:+.1} %)", more[0], more[1]);
        }
    }
    Ok(fine)
}

fn show_folder(path: &Path, as_json: bool) -> Result<bool, String> {
    if !path.is_dir() {
        return Err(format!("{} is not a folder", path.display()));
    }
    let found = folder::find(path);
    let all = folder::weigh_all(&found.files, &Arc::<Watch>::default())?;
    let failed = all.iter().filter(|(_, r)| r.is_err()).count();
    if as_json {
        let one = |(p, r): &(PathBuf, Result<Report, String>)| match r {
            Ok(r) => {
                let mut v = json::head(r);
                if let Some(i) = r.by_size().into_iter().find(|i| r.items[*i].kind != Kind::File) {
                    let i = &r.items[i];
                    v["largest"] = json!({ "type": i.kind.code(), "name": i.name, "bytes": i.bytes });
                }
                v
            }
            Err(e) => json!({ "path": p.display().to_string(), "error": e }),
        };
        let backups: Vec<_> = found.backups.iter().map(|(p, n)| json!({ "path": p.display().to_string(), "on_disk": n })).collect();
        out_json(&json!({ "files": all.iter().map(one).collect::<Vec<_>>(), "backups": backups }));
    } else {
        out(&print::folder(path, &all, &found.backups));
    }
    match failed {
        0 => Ok(true),
        n => Err(format!("{} could not be read", text::many(n, "file", "files"))),
    }
}

fn check(a: &Check) -> Result<bool, String> {
    let config = match &a.config {
        Some(c) => c.clone(),
        None => {
            let here = a.paths.first().map(|p| if p.is_dir() { p.as_path() } else { p.parent().unwrap_or(p) }).unwrap_or(Path::new("."));
            Config::look(Path::new("."))
                .or_else(|| Config::look(here))
                .ok_or_else(|| format!("there is no {} here or in a folder above. `bweigh init` writes one", budget::FILE_NAME))?
        }
    };
    let config = Config::load(&config)?;
    let mut files = Vec::new();
    for p in &a.paths {
        if p.is_dir() {
            files.extend(folder::find(p).files);
        } else {
            files.push(p.clone());
        }
    }
    files.sort();
    files.dedup();
    if files.is_empty() {
        return Err("there are no .blend files here".into());
    }
    let mut used = Vec::new();
    let mut all: Vec<(PathBuf, Result<(Report, Vec<Over>), String>)> = Vec::new();
    for (p, r) in folder::weigh_all(&files, &Arc::default())? {
        let (budget, by) = config.budget_for(&p);
        used.extend(by);
        // A damaged file has numbers that are too small, so it must not pass.
        let r = r.and_then(|r| if r.problems.is_empty() { Ok(r) } else { Err(r.problems.join(" ")) });
        all.push((p, r.map(|r| (budget.check(&r), r)).map(|(o, r)| (r, o))));
    }
    let failed = all.iter().filter(|(_, r)| r.is_err()).count();
    let over = all.iter().filter(|(_, r)| r.as_ref().is_ok_and(|r| !r.1.is_empty())).count();
    if a.json {
        let one = |(p, r): &(PathBuf, Result<(Report, Vec<Over>), String>)| match r {
            Ok((r, o)) => json!({ "path": p.display().to_string(), "ok": o.is_empty(), "on_disk": r.on_disk, "inside": r.inside, "exceeded": o }),
            Err(e) => json!({ "path": p.display().to_string(), "ok": false, "error": e }),
        };
        out_json(&json!({ "ok": failed + over == 0, "files": all.iter().map(one).collect::<Vec<_>>() }));
    } else {
        out(&if a.github { print::github(&all) } else { print::check(&all) });
    }
    for o in config.idle(&used) {
        eprintln!("bweigh: the override for {o} fits no file that was checked");
    }
    match failed {
        0 => Ok(over == 0),
        n => Err(format!("{} could not be read", text::many(n, "file", "files"))),
    }
}

fn init(folder: &Path) -> Result<bool, String> {
    use std::io::Write as _;
    let p = folder.join(budget::FILE_NAME);
    // Only if it is new, also when two run at once
    let mut f = std::fs::File::create_new(&p).map_err(|e| format!("{}: {e}", p.display()))?;
    f.write_all(budget::STARTER.as_bytes()).map_err(|e| format!("{}: {e}", p.display()))?;
    out(&format!("Wrote {}. Change the limits, then run `bweigh check`.", p.display()));
    Ok(true)
}

fn main() -> ExitCode {
    let done = match Cli::parse().what {
        Do::Inspect(a) => inspect(&a),
        Do::Diff(a) => diff(&a),
        Do::Folder { folder, json } => show_folder(&folder, json),
        Do::Check(a) => check(&a),
        Do::Init { folder } => init(&folder),
    };
    match done {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("bweigh: {e}");
            ExitCode::from(2)
        }
    }
}
