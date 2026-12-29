//! Files that Blender 5.2 wrote, see tools/fixtures.py. What is in them is known.

use blendweigh_engine::diff::{What, compare};
use blendweigh_engine::weigh::{bytes_at, weigh, weigh_input};
use blendweigh_engine::{Found, Input, Item, Packing, Report, State, advice, compressed_size};
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn file(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/files").join(name)
}

fn open(name: &str) -> Report {
    let r = weigh(&file(name)).unwrap();
    assert_eq!(r.items.iter().map(|i| i.bytes).sum::<u64>(), r.inside);
    assert!((r.items.iter().map(|i| i.on_disk).sum::<f64>() / r.on_disk as f64 - 1.0).abs() < 0.01);
    assert!(r.problems.is_empty(), "{:?}", r.problems);
    assert_eq!((r.version.as_str(), r.packing), ("5.2", Packing::Zstd));
    assert_eq!(r.preview.as_ref().map(|p| p.size), Some([128, 128]));
    r
}

fn item<'a>(r: &'a Report, code: &str, name: &str) -> &'a Item {
    r.items.iter().find(|i| i.kind.is(code) && i.name == name).unwrap_or_else(|| panic!("no {name}"))
}

fn part(i: &Item, what: &str, name: &str) -> u64 {
    i.parts.iter().find(|p| p.what == what && p.name == name).unwrap_or_else(|| panic!("no {what} {name} in {:?}", i.parts)).bytes
}

#[test]
fn a_mesh_is_taken_apart() {
    let r = open("packed.blend");
    let m = item(&r, "ME", "Sheet");
    assert_eq!(["vertices", "edges", "faces", "weights", "vertex_groups"].map(|n| m.number(n)), [1600, 3120, 1521, 1600, 1]);
    // Three numbers of 4 bytes for each vertex, 64 for two headers and 32 for the note in between
    assert_eq!(part(m, "Positions of vertices", ""), 1600 * 12 + 96);
    assert_eq!(part(m, "Attribute", "UVMap"), 1521 * 4 * 8 + 96);
    assert_eq!(part(m, "Attribute", "wear"), 1600 * 4 + 96);
    // Each vertex has a block of its own for its weights: 16 in the list, 32 for the header, 8 for the weight.
    assert_eq!(part(m, "Vertex weights", ""), 1600 * (16 + 32 + 8) + 32);
    assert_eq!(m.state, State::Used);
}

#[test]
fn keys_pictures_and_texts() {
    let r = open("packed.blend");
    let k = item(&r, "KE", "Key");
    assert_eq!((k.number("shape_keys"), k.number("points")), (2, 1600));
    assert_eq!(part(k, "Shape key", "Bump"), 1600 * 12 + 32);
    let a = item(&r, "AC", "Slide");
    assert_eq!((a.number("keyframes"), a.number("channels")), (300, 3));
    assert_eq!(part(a, "Keyframes", "location"), 3 * (100 * 72 + 32));
    let i = item(&r, "IM", "Paint");
    assert_eq!((i.number("width"), i.number("height"), i.packed[0].media.format), (64, 32, "PNG"));
    assert_eq!(i.state, State::Used);
    assert_eq!(item(&r, "MA", "Painted").number("nodes"), 3);
    for (code, name) in [("ME", "Old sheet"), ("IM", "Paint copy"), ("TX", "Notes")] {
        assert_eq!(item(&r, code, name).state, State::Kept, "{name}");
    }
    let tips = advice::for_file(&r);
    assert!(tips.iter().any(|t| t.what == "3 items are only kept by a fake user."), "{tips:?}");
}

#[test]
fn other_kinds() {
    let r = open("kinds.blend");
    let m = item(&r, "ME", "Sculpt");
    // 49 faces, 4 corners, and 5 x 5 points at level 3
    assert_eq!((m.number("multires_level"), m.number("multires_points")), (3, 49 * 4 * 25));
    assert_eq!(item(&r, "AR", "Armature").number("bones"), 1);
    assert_eq!(item(&r, "CU", "Wire").number("points"), 50);
    assert_eq!((item(&r, "CV", "Fur").number("points"), item(&r, "CV", "Fur").number("strands")), (240, 30));
    assert_eq!(item(&r, "PT", "Dust").number("points"), 500);
    let s = item(&r, "SO", "tone.wav");
    assert_eq!((s.packed[0].media.format, s.packed[0].bytes), ("WAV", 16_044));
    assert!(s.links.is_empty());
}

#[test]
fn links_are_followed() {
    let r = open("links.blend");
    let found = |code, name| item(&r, code, name).links[0].found;
    assert_eq!(found("IM", "here.png"), Found::Yes);
    assert_eq!([found("IM", "gone.png"), found("SO", "gone.wav"), found("LI", "lib_gone.blend")], [Found::Missing; 3]);
    let o = item(&r, "OB", "Shared object");
    assert_eq!((o.library.as_deref(), o.state), (Some("//lib_gone.blend"), State::Used));
    assert!(!item(&r, "OB", "Holder").is_linked());
}

#[test]
fn two_versions_are_compared() {
    let all = compare(&open("packed.blend"), &open("next.blend"));
    let find = |name: &str| all.iter().find(|c| c.name == name && c.kind.is("ME") || c.name == name && c.kind.is("AC")).unwrap();
    assert_eq!([find("Old sheet"), find("New sheet"), find("Slide"), find("Sheet")].map(|c| c.what), [What::Removed, What::Added, What::Grew, What::Same]);
    let s = find("Slide");
    assert_eq!((s.by(), s.most.as_ref().map(|m| m.0.as_str())), (3 * 100 * 72, Some("Keyframes")));
    assert_eq!(all[0].name, "Old sheet");
    assert!(all.windows(2).all(|w| w[0].by().abs() >= w[1].by().abs()));
    let same = compare(&open("next.blend"), &open("next.blend"));
    assert!(same.iter().all(|c| c.what == What::Same));
}

/// Blender's own compression and the measured one have to agree.
#[test]
fn the_compressed_size_is_that_of_blender() {
    let r = open("packed.blend");
    let mine = compressed_size(&r.path, &Arc::default()).unwrap();
    assert!((mine as f64 / r.on_disk as f64 - 1.0).abs() < 0.02, "{mine} and {}", r.on_disk);
}

/// A real file, cut and damaged in its compressed form.
#[test]
fn damaged_compression_is_reported() {
    let whole = std::fs::read(file("packed.blend")).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let f = dir.path().join("a.blend");
    for n in [4, 50, 1000, 60_000, whole.len() - 30, whole.len() - 1] {
        std::fs::write(&f, &whole[..n]).unwrap();
        if let Ok(r) = weigh(&f) {
            assert_eq!(r.items.iter().map(|i| i.bytes).sum::<u64>(), r.inside);
        }
        for bit in [1, 0x80] {
            let mut b = whole.clone();
            b[n - 1] ^= bit;
            std::fs::write(&f, &b).unwrap();
            if let Ok(r) = weigh(&f) {
                assert_eq!(r.items.iter().map(|i| i.bytes).sum::<u64>(), r.inside);
            }
        }
    }
}

/// What Blender wrote, with numbers changed where they matter: in the headers of the blocks, at the
/// beginning of their contents and in the list of types.
#[test]
fn damaged_contents_do_no_harm() {
    let rounds = std::env::var("BLENDWEIGH_ROUNDS").ok().and_then(|r| r.parse().ok()).unwrap_or(150);
    std::thread::scope(|s| {
        for (k, name) in ["packed.blend", "next.blend", "links.blend", "kinds.blend"].into_iter().enumerate() {
            s.spawn(move || {
                let whole = bytes_at(&file(name).as_path().into(), 0, u64::MAX).unwrap();
                let mut places = Vec::new();
                let mut at = 17;
                while at + 32 <= whole.len() {
                    let len = u64::from_le_bytes(whole[at + 16..at + 24].try_into().unwrap()) as usize;
                    let most = if whole[at..].starts_with(b"DNA1") { 60_000 } else { 300 };
                    places.extend(at..at + 32 + len.min(most));
                    at += 32 + len;
                }
                assert_eq!(at, whole.len());
                let mut seed = 0x9e37_79b9_7f4a_7c15u64.wrapping_mul(k as u64 + 1);
                let mut next = |n: usize| {
                    seed ^= seed << 13;
                    seed ^= seed >> 7;
                    seed ^= seed << 17;
                    (seed >> 11) as usize % n
                };
                for _ in 0..rounds {
                    let mut b = whole.clone();
                    for _ in 0..=next(20) {
                        b[places[next(places.len())]] = [0, 0xff, 0x7f, 0x80, 1, next(256) as u8][next(6)];
                    }
                    if let Ok(r) = weigh_input(Path::new("C:/no folder/a.blend"), &Input::Bytes(b.into()), &Arc::default()) {
                        assert_eq!(r.items.iter().map(|i| i.bytes).sum::<u64>(), r.inside);
                        advice::for_file(&r);
                        (0..r.items.len()).for_each(|i| drop(advice::for_item(&r, i)));
                    }
                }
            });
        }
    });
}
