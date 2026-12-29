//! The real window, drawn into memory, with a mouse and keys that follow a script. Needs a graphics
//! card or a program that acts as one. Without it, these tests say so and pass.

use std::path::Path;
use std::process::Command;

/// `DIR` in a script is a new folder with the test files in it.
fn play(script: &str) {
    let dir = tempfile::tempdir().unwrap();
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("../engine/tests/files");
    for f in ["packed.blend", "next.blend", "links.blend", "kinds.blend", "here.png"] {
        std::fs::copy(from.join(f), dir.path().join(f)).unwrap();
    }
    std::fs::write(dir.path().join("broken.blend"), "BLENDER").unwrap();
    let whole = std::fs::read(from.join("packed.blend")).unwrap();
    std::fs::write(dir.path().join("cut.blend"), &whole[..whole.len() / 2]).unwrap();
    let before = state(dir.path());
    let file = dir.path().join("steps.txt");
    let place = dir.path().to_string_lossy().replace('\\', "/");
    std::fs::write(&file, script.replace("DIR", &place)).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_blendweigh")).arg("--script").arg(&file).output().unwrap();
    let (said, errors) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    if !out.status.success() && said.is_empty() && !errors.contains("panicked") {
        assert!(std::env::var_os("BLENDWEIGH_NEEDS_WINDOW").is_none(), "{errors}");
        eprintln!("not tested, there is no graphics card: {errors}");
        return;
    }
    assert!(out.status.success(), "{said}\n{errors}");
    std::fs::remove_file(file).unwrap();
    assert_eq!(state(dir.path()), before, "the program only reads");
}

/// Names, contents and times of all files in a folder
fn state(folder: &Path) -> Vec<(std::path::PathBuf, Vec<u8>, std::time::SystemTime)> {
    let mut v: Vec<_> = std::fs::read_dir(folder)
        .unwrap()
        .map(|e| e.unwrap().path())
        .map(|p| (p.clone(), std::fs::read(&p).unwrap(), p.metadata().unwrap().modified().unwrap()))
        .collect();
    v.sort();
    v
}

#[test]
fn a_file_is_opened_searched_and_taken_apart() {
    play(
        "
        expect Why is this .blend file so big?
        drop DIR/packed.blend
        wait
        expect 910 kB
        expect Blender 5.2
        expect 39 items
        expect 3 items are only kept by a fake user.
        # A group, on the left
        press Meshes
        expect 2 of 39 items
        press Meshes
        expect 39 items
        press Not needed by a scene
        expect 3 of 39 items
        press Back to Everything
        expect 39 items
        # A row of the list, its parts and its neighbours
        press Mesh Sheet
        expect Positions of vertices
        expect Needed by a scene
        wheel 1200 600 -30
        press Go to Material Painted
        expect In numbers
        wheel 1200 600 -30
        press Go to Image Paint
        wait
        expect 64 x 32
        without cannot be shown
        wheel 600 700 30
        press Mesh Sheet
        press Show on the map
        press Back to Everything
        key Escape
        press Search by name or type
        type old
        expect 1 of 39 items
        press Show all
        expect 39 items
        press Sort by Name
        press Sort by Name
        expect Name (reversed)
        key ctrl W
        expect Why is this .blend file so big?
        ",
    );
}

#[test]
fn the_map_can_be_clicked() {
    play(
        "
        do example
        wait
        # The heading of the meshes, then the island itself
        click 420 141
        expect 12 of 73 items
        key Escape
        expect 73 items
        double 420 330
        expect Everything
        expect Corners of faces
        move 420 330
        frames 40
        key Escape
        expect Details
        key Escape
        expect How to make it smaller
        # With the keys only
        key ArrowDown
        key ArrowDown
        expect Pixels
        key Enter
        expect Packed picture
        wait
        do only these
        expect 2 of 73 items
        # Small windows
        size 980x620
        expect Everything
        size 400x300
        size 2560x1440
        expect Everything
        ",
    );
}

#[test]
fn two_versions_are_compared() {
    play(
        "
        press View: Compare
        expect Two files are needed to compare
        drop DIR/packed.blend
        drop DIR/next.blend
        wait
        press View: Compare
        expect -7.43 kB
        press Changes: Added
        expect New sheet
        without Old sheet
        press Changes: All
        press -60.9 kB
        expect What changed in it
        press +21.6 kB
        expect 300 to 600
        press Swap before and after
        expect +7.43 kB
        ",
    );
}

#[test]
fn a_folder_is_checked() {
    play(
        "
        drop DIR
        wait
        expect 6
        expect //gone.png
        expect //lib_gone.blend
        expect ends within its first line
        press links.blend
        expect Show its contents
        press Show its contents
        wait
        expect 3
        press With missing files
        expect 3 of
        press View: Folder
        key ArrowDown
        key Enter
        wait
        press Read again
        wait
        ",
    );
}

#[test]
fn what_cannot_be_read_is_said() {
    play(
        "
        drop DIR/here.png
        expect Not a .blend file: here.png
        drop DIR/broken.blend
        wait
        expect broken.blend could not be read
        drop DIR/cut.blend
        wait
        expect cut.blend
        drop DIR/links.blend
        wait
        press Read again
        wait
        expect Read again. On disk 0 B, before compression 0 B
        press Close the message
        without Read again. On disk
        ",
    );
}
