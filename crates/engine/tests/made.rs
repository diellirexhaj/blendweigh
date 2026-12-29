//! Files built by hand, whole and broken.

mod common;

use blendweigh_engine::kinds::Kind;
use blendweigh_engine::weigh::{weigh, weigh_input};
use blendweigh_engine::{Found, Input, Item, Packing, Report, State};
use common::{Maker, WAYS, Way, scene};

fn item<'a>(r: &'a Report, name: &str) -> &'a Item {
    r.items.iter().find(|i| i.name == name).unwrap_or_else(|| panic!("no {name} in {:?}", r.items.iter().map(|i| &i.name).collect::<Vec<_>>()))
}

/// From memory: a virus scanner looks at each new file, and there are thousands.
fn weigh_bytes(b: &[u8]) -> Result<Report, String> {
    weigh_input(std::path::Path::new("C:/no folder/a.blend"), &Input::Bytes(b.into()), &Default::default())
}

/// Every byte has to be in exactly one item, whatever happens.
fn adds_up(r: &Report) {
    assert_eq!(r.items.iter().map(|i| i.bytes).sum::<u64>(), r.inside);
    let disk: f64 = r.items.iter().map(|i| i.on_disk).sum();
    assert!(disk <= r.on_disk as f64 + 1.0, "{disk} of {}", r.on_disk);
    for i in &r.items {
        assert!(i.parts.is_empty() || i.parts.iter().map(|p| p.bytes).sum::<u64>() == i.bytes, "{i:?}");
    }
}

#[test]
fn all_layouts_say_the_same() {
    let dir = tempfile::tempdir().unwrap();
    for way in WAYS {
        let m = scene(way);
        let r = weigh(&m.store(dir.path(), "a.blend")).unwrap();
        adds_up(&r);
        assert_eq!((r.inside, r.on_disk, r.packing), (m.out.len() as u64, m.out.len() as u64, Packing::None), "{way:?}");
        assert!(r.problems.is_empty(), "{:?}", r.problems);
        let state = |n| item(&r, n).state;
        assert_eq!([state("Main"), state("Cube"), state("Red")], [State::Used; 3], "{way:?}");
        assert_eq!([state("Old"), state("Blue"), state("Gone")], [State::Kept; 3]);
        assert_eq!([state("Nobody"), state("Wheel")], [State::Unused; 2]);

        let mesh = r.items.iter().find(|i| i.kind.is("ME") && i.name == "Cube").unwrap();
        let (head, p) = (way.head() as u64, way.ptr() as u64);
        let id = 3 * p + 66 + 2 + 4;
        assert_eq!(mesh.bytes, (head + id + 2 * p + 8) + (head + p) + (head + 40_000), "{way:?}");
        assert_eq!((mesh.number("vertices"), mesh.number("faces"), mesh.blocks), (2000, 6, 3));
        assert_eq!((mesh.parts[0].what.as_str(), mesh.parts[0].bytes), ("Positions of vertices", head + 40_000));
        let names = |v: &[u32]| v.iter().map(|i| r.items[*i as usize].name.clone()).collect::<Vec<_>>();
        assert_eq!((names(&mesh.uses), names(&mesh.used_by)), (vec!["Red".to_string()], vec!["Cube".to_string()]));
        // The same vertices as in the other mesh
        assert_eq!(item(&r, "Old").copy_of.map(|i| r.items[i as usize].name.as_str()), Some("Cube"));

        let packed = item(&r, "Packed");
        assert_eq!((packed.packed[0].media.format, packed.packed[0].media.size), ("PNG", Some((512, 256))));
        assert!(packed.links.is_empty());
        let missing: Vec<_> = r.missing().map(|(_, l)| l.path.as_str()).collect();
        assert_eq!(missing, ["//gone.png", "//parts.blend"]);
        let wheel = item(&r, "Wheel");
        assert_eq!((wheel.kind, wheel.library.as_deref()), (Kind::Data(*b"ME"), Some("//parts.blend")));
        // The rows of the preview are stored from the bottom, and there is one here.
        assert_eq!(r.preview.as_ref().map(|p| (p.size, p.rgba[4])), Some(([2, 1], 4)));
    }
}

#[test]
fn versions_have_their_names() {
    let dir = tempfile::tempdir().unwrap();
    let names = WAYS.map(|w| weigh(&scene(w).store(dir.path(), "a.blend")).unwrap().version);
    assert_eq!(names, ["2.49", "2.49", "4.4", "2.79", "5.2"]);
}

#[test]
fn what_is_no_blend_file_is_said_so() {
    let dir = tempfile::tempdir().unwrap();
    let f = dir.path().join("a.blend");
    for (bytes, want) in [
        (&b""[..], "not a .blend"),
        (b"hello, this is text", "not a .blend"),
        (b"BLENDER", "ends within"),
        (b"BLENDER+v300aaaaaaaa", "does not know"),
        (b"BLENDER17-02v0600____", "does not know"),
        (b"BLENDER99-01v0502____", "does not know"),
    ] {
        std::fs::write(&f, bytes).unwrap();
        let e = weigh(&f).unwrap_err();
        assert!(e.contains(want), "{e}");
    }
    assert!(weigh(dir.path()).is_err());
    assert!(weigh(&dir.path().join("nothing.blend")).is_err());
}

#[test]
fn a_cut_file_still_shows_what_is_there() {
    let dir = tempfile::tempdir().unwrap();
    let whole = scene(Way::Wide);
    // In the middle of the first large mesh. The list of types is at the end, so there are no names.
    let mut m = Maker::new(Way::Wide);
    m.out = whole.out[..20_000].to_vec();
    let r = weigh(&m.store(dir.path(), "a.blend")).unwrap();
    adds_up(&r);
    assert_eq!(r.inside, 20_000);
    assert!(r.problems[0].contains("ends too early") && r.problems[1].contains("no names"), "{:?}", r.problems);
    assert!(r.items.iter().any(|i| i.kind.is("ME") && i.bytes > 10_000));

    // Any other length
    for n in (17..whole.out.len()).step_by(13).chain(whole.out.len() - 400..whole.out.len()) {
        m.out = whole.out[..n].to_vec();
        let r = weigh_bytes(&m.out).unwrap();
        adds_up(&r);
        assert_eq!(r.inside, n as u64);
        assert!(!r.problems.is_empty(), "{n}");
    }
    m.out = [whole.out.clone(), vec![7; 50]].concat();
    let r = weigh(&m.store(dir.path(), "a.blend")).unwrap();
    adds_up(&r);
    assert_eq!(item(&r, "After the end").bytes, 50);
}

/// Bytes changed at random, in all layouts. It may say anything, but it has to come back, and the
/// bytes have to add up. `BLENDWEIGH_ROUNDS` makes it longer.
#[test]
fn damaged_files_do_no_harm() {
    let rounds = std::env::var("BLENDWEIGH_ROUNDS").ok().and_then(|r| r.parse().ok()).unwrap_or(3000);
    std::thread::scope(|s| {
        for (k, way) in WAYS.into_iter().enumerate() {
            s.spawn(move || {
                let whole = scene(way);
                let mut seed = 0x9e37_79b9_7f4a_7c15u64.wrapping_mul(k as u64 + 1);
                let mut next = |n: usize| {
                    seed ^= seed << 13;
                    seed ^= seed >> 7;
                    seed ^= seed << 17;
                    (seed >> 11) as usize % n
                };
                let mut m = Maker::new(way);
                // Nearly everything but the vertices
                let ends: Vec<usize> = (12..1500).chain(41_000..42_500).chain(82_000..whole.out.len()).filter(|i| *i < whole.out.len()).collect();
                for _ in 0..rounds {
                    m.out.clone_from(&whole.out);
                    for _ in 0..=next(6) {
                        let at = ends[next(ends.len())];
                        m.out[at] = [0, 0xff, 0x7f, 0x80, 1, next(256) as u8][next(6)];
                    }
                    if let Ok(r) = weigh_bytes(&m.out) {
                        adds_up(&r);
                        blendweigh_engine::advice::for_file(&r);
                        assert_eq!(r.inside, m.out.len() as u64);
                    }
                }
            });
        }
    });
}

/// A length that says more than there is must not be believed.
#[test]
fn claims_are_not_believed() {
    let dir = tempfile::tempdir().unwrap();
    for len in [1 << 20, 1 << 40, i64::MAX as u64, u64::MAX] {
        let mut m = Maker::new(Way::Wide);
        m.head("ME", len, 5, 7, u64::MAX >> 1);
        m.out.extend([0; 100]);
        let r = weigh(&m.store(dir.path(), "a.blend")).unwrap();
        adds_up(&r);
        assert_eq!(r.inside, m.out.len() as u64);
    }
}

/// The path of a link must not make the computer talk to another one.
#[test]
fn other_computers_are_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    for path in ["\\\\server\\share\\a.png", "\\\\?\\UNC\\server\\share\\a.png"] {
        let mut m = Maker::new(Way::Wide);
        m.put("IM", 600, "Image", &[("id.name", common::V::T("IMFar")), ("name", common::V::T(path)), ("source", common::V::I(1))]);
        m.dna();
        m.end();
        let r = weigh(&m.store(dir.path(), "a.blend")).unwrap();
        assert_eq!(item(&r, "Far").links[0].found, Found::Network, "{path}");
    }
}
