//! The program as a script would call it.

use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

fn files() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../engine/tests/files")
}

/// Exit code, output, errors
fn run_in(folder: &Path, args: &[&str]) -> (i32, String, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_bweigh")).current_dir(folder).args(args).output().unwrap();
    let text = |b: Vec<u8>| String::from_utf8(b).unwrap();
    (o.status.code().unwrap(), text(o.stdout), text(o.stderr))
}

fn run(args: &[&str]) -> (i32, String, String) {
    run_in(&files(), args)
}

fn json(args: &[&str], code: i32) -> Value {
    let (c, out, err) = run(args);
    assert_eq!(c, code, "{err}");
    serde_json::from_str(&out).unwrap()
}

/// A folder with two test files and limits
fn project(limits: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("sub")).unwrap();
    std::fs::copy(files().join("packed.blend"), dir.path().join("packed.blend")).unwrap();
    std::fs::copy(files().join("links.blend"), dir.path().join("sub/links.blend")).unwrap();
    std::fs::write(dir.path().join("sub/links.blend1"), [0; 500]).unwrap();
    std::fs::write(dir.path().join("blendweigh.toml"), limits).unwrap();
    dir
}

#[test]
fn inspect_shows_the_items_and_what_to_do() {
    let (code, out, _) = run(&["inspect", "packed.blend"]);
    assert_eq!(code, 0);
    for want in ["before compression", "compressed with Zstandard", "1,600 vertices", "is an estimate", "24 more, --all", "Purge Unused Data"] {
        assert!(out.contains(want), "{want} is not in\n{out}");
    }
    let v = json(&["inspect", "packed.blend", "--json", "--compressed"], 0);
    let items = v["items"].as_array().unwrap();
    assert_eq!(items.iter().map(|i| i["bytes"].as_u64().unwrap()).sum::<u64>(), v["inside"].as_u64().unwrap());
    assert_eq!((v["compression"].as_str(), v["item_sizes_on_disk"].as_str()), (Some("zstd"), Some("estimate")));
    assert!(v["compressed"].as_u64().unwrap().abs_diff(v["on_disk"].as_u64().unwrap()) < 5000);
    assert_eq!(
        (items[0]["name"].as_str(), items[0]["type"]["code"].as_str(), items[0]["numbers"]["vertices"].as_u64()),
        (Some("Sheet"), Some("ME"), Some(1600))
    );
}

#[test]
fn inspect_filters_and_sorts() {
    let names = |args: &[&str]| -> Vec<String> {
        let v = json(&[&["inspect", "packed.blend", "--json"], args].concat(), 0);
        v["items"].as_array().unwrap().iter().map(|i| i["name"].as_str().unwrap().to_string()).collect()
    };
    assert_eq!(names(&["--type", "meshes"]), ["Sheet", "Old sheet"]);
    assert_eq!(names(&["--type", "ME", "--sort", "name"]), ["Old sheet", "Sheet"]);
    assert_eq!(names(&["--unused"]), ["Old sheet", "Paint copy", "Notes"]);
    assert_eq!(names(&["--search", "PAINT", "--type", "image"]), ["Paint", "Paint copy"]);
    let (code, _, err) = run(&["inspect", "packed.blend", "--type", "volume"]);
    assert!(code == 2 && err.contains("no \"volume\"") && err.contains("mesh"), "{err}");
    let (code, out, _) = run(&["inspect", "packed.blend", "--item", "Paint"]);
    assert!(code == 0 && out.contains("Used by: Material \"Painted\"") && out.contains("64 x 32 pixels"), "{out}");
    assert_eq!(run(&["inspect", "packed.blend", "--item", "Nobody"]).0, 2);
}

#[test]
fn diff_has_a_limit_for_growth() {
    let (code, out, _) = run(&["diff", "packed.blend", "next.blend"]);
    assert!(code == 0 && out.contains("removed") && out.contains("Keyframes +21.6 kB"), "{out}");
    let v = json(&["diff", "links.blend", "packed.blend", "--json", "--max-growth", "10"], 1);
    assert_eq!(v["ok"], false);
    assert!(v["changes"].as_array().unwrap().iter().any(|c| c["change"] == "added" && c["name"] == "Sheet"));
    assert_eq!(run(&["diff", "packed.blend", "next.blend", "--max-growth", "0"]).0, 0);
    assert_eq!(run(&["diff", "packed.blend", "next.blend", "--max-growth", "-3"]).0, 2);
    let (_, out, _) = run(&["diff", "packed.blend", "packed.blend"]);
    assert!(out.contains("Every item has the same size"));
    let (_, out, _) = run(&["diff", "packed.blend", "next.blend", "--markdown"]);
    assert!(out.contains("| \\-60") || out.contains("| -60.9 kB | removed |"), "{out}");
}

#[test]
fn folder_lists_files_and_what_is_missing() {
    let dir = project("");
    let (code, out, _) = run_in(dir.path(), &["folder"]);
    assert_eq!(code, 0);
    for want in ["2 .blend files", "1 backup", "Mesh \"Sheet\"", "//gone.png", "//gone.wav", "//lib_gone.blend"] {
        assert!(out.contains(want), "{want} is not in\n{out}");
    }
    std::fs::write(dir.path().join("bad.blend"), "no").unwrap();
    let (code, out, err) = run_in(dir.path(), &["folder", ".", "--json"]);
    let v: Value = serde_json::from_str(&out).unwrap();
    assert!(code == 2 && err.contains("1 file could not be read"));
    assert_eq!((v["files"].as_array().unwrap().len(), v["backups"][0]["on_disk"].as_u64()), (3, Some(500)));
}

#[test]
fn check_fails_when_a_limit_is_passed() {
    let dir = project("[budget]\nmax_file_size = '200 KB'\n");
    let (code, out, _) = run_in(dir.path(), &["check"]);
    assert!(code == 0 && out.contains("2 files checked, 0 over budget"), "{out}");

    let dir = project(
        "[budget]\nmax_file_size = '100 KB'\nmax_unused = '10 KB'\nmax_missing = 0\nmax_image = 32\nmax_vertices = 1000\n[[override]]\nfiles = ['sub/**']\nmax_missing = 'off'\n[[override]]\nfiles = ['nowhere/*']\n",
    );
    // From another folder the limits are found next to the files.
    let (code, out, err) = run_in(&files(), &["check", dir.path().to_str().unwrap(), "--json"]);
    let v: Value = serde_json::from_str(&out).unwrap();
    assert!(code == 1 && err.contains("nowhere/*"), "{err}");
    let limits: Vec<_> = v["files"][0]["exceeded"].as_array().unwrap().iter().map(|o| o["limit"].as_str().unwrap()).collect();
    assert_eq!(limits, ["max_file_size", "max_unused", "max_image", "max_vertices"]);
    assert_eq!(v["files"][1]["ok"], true);
    let (code, out, _) = run_in(dir.path(), &["check", "--github"]);
    assert!(
        code == 1 && out.contains("::error file=./packed.blend,title=blendweigh max_vertices::Vertices of one mesh: 1,600, allowed 1,000 (Mesh \"Sheet\")"),
        "{out}"
    );
}

#[test]
fn check_does_not_pass_what_it_could_not_read() {
    let dir = project("[budget]\nmax_file_size = '1 GB'\n");
    let whole = std::fs::read(files().join("packed.blend")).unwrap();
    std::fs::write(dir.path().join("cut.blend"), &whole[..whole.len() / 2]).unwrap();
    let (code, out, _) = run_in(dir.path(), &["check"]);
    assert!(code == 2 && out.contains("error"), "{out}");
    std::fs::write(dir.path().join("blendweigh.toml"), "[budget]\nmax_size = 3").unwrap();
    let (code, _, err) = run_in(dir.path(), &["check"]);
    assert!(code == 2 && err.contains("max_size"), "{err}");
}

#[test]
fn init_does_not_overwrite() {
    let dir = tempfile::tempdir().unwrap();
    let (code, _, err) = run_in(dir.path(), &["check"]);
    assert!(code == 2 && err.contains("bweigh init"), "{err}");
    assert_eq!(run_in(dir.path(), &["init"]).0, 0);
    assert_eq!(run_in(dir.path(), &["init"]).0, 2);
    let (code, _, err) = run_in(dir.path(), &["check"]);
    assert!(code == 2 && err.contains("no .blend files"), "{err}");
}

#[test]
fn wrong_use() {
    for args in [&["inspect"][..], &["inspect", "none.blend"], &["inspect", "here.png"], &["folder", "none"], &["diff", "packed.blend"], &["nothing"]] {
        let (code, out, err) = run(args);
        assert!(code == 2 && out.is_empty() && !err.is_empty(), "{args:?}");
    }
}
