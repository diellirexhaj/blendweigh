<p align="center"><img src="docs/icon.svg" width="76" alt=""></p>

<h1 align="center">Blendweigh</h1>

<p align="center">Shows why your .blend file is so big, and what to do about it.<br>Free, open source, one program. It does not need Blender and never changes your files.</p>

<p align="center"><a href="#get-it">Get it</a> · <a href="#what-it-shows">What it shows</a> · <a href="#without-the-window">Without the window</a> · <a href="#how-the-numbers-are-made">How the numbers are made</a> · <a href="#what-it-cannot-do">What it cannot do</a></p>

<p align="center">
<img src="docs/map.png" width="860" alt="A map of a .blend file. Every item is a tile as large as its share: a mesh called Island takes almost half. Below is the same as a list, on the right are the parts of the chosen mesh and a tip."><br>
<sub>The real program with its example. The second UV map of the island is a copy of the first, and takes about a tenth of the file.</sub>
</p>

A .blend file grows over the months. An old version of a mesh that a fake user keeps, a sky that was packed at full size, twenty copies of the same rock. In Blender you see none of that by size. Drop the file on Blendweigh and the biggest things are the biggest tiles.

## What it shows

- **Every item with its size:** meshes, images, actions, shape keys, node trees, fonts, sounds, and also what Blender keeps for itself. Nothing is left out: the tiles add up to the size of the file.
- **What makes it heavy:** vertices, keyframes, shape keys, every single attribute and UV map, packed pictures with their pixel size and a view of the picture.
- **What nothing needs:** items that no scene uses, items that only a fake user keeps, and exact copies of large data.
- **How to make it smaller:** the menu in Blender for each case, and how much it can bring at most.

| | |
| --- | --- |
| ![Two versions of a file, with what was removed, shrank, grew and was added](docs/compare.png) | ![A folder with five files and the missing files of one of them](docs/folder.png) |
| **Compare** two versions. The biggest change comes first, and you see which part of an item changed. | **Check a folder.** All files with their size and biggest item, and the linked libraries, images, sounds and caches that are missing. |

Click a tile to see its details, double-click to go into it, press Escape to go back. The list can be searched and sorted, and works with the arrow keys.

## Get it

**Windows:** download [blendweigh-windows-x64.zip](https://github.com/diellirexhaj/blendweigh/releases/latest/download/blendweigh-windows-x64.zip), unpack it and start `blendweigh.exe`. Nothing gets installed. `bweigh.exe` for the terminal is in it too. The files are not signed, so Windows may show "Windows protected your PC". Choose *More info*, then *Run anyway*.

**Or build it** with [Rust](https://rustup.rs) 1.95 or newer:

```
git clone https://github.com/diellirexhaj/blendweigh
cd blendweigh
cargo run --release
```

Then press *Try the example*, or drop a `.blend` file or a folder on the window. It needs a graphics card with OpenGL.

It is made to read files from Blender 2.5 to 5.2, not compressed or compressed with gzip or Zstandard, from 32-bit and 64-bit systems. **Only files from Blender 5.2 were really tried**, see [below](#how-well-it-works).

## Without the window

`bweigh` does the same in a terminal:

```
cargo install --path crates/cli

bweigh inspect island.blend                  # what is in it, the largest first, and tips
bweigh inspect island.blend --item Island    # one item with all its parts
bweigh inspect island.blend --unused         # what no scene needs
bweigh diff old.blend new.blend              # what changed, the biggest first
bweigh folder .                              # all .blend files and what is missing
bweigh check                                 # compare with the limits in blendweigh.toml
```

```console
$ bweigh inspect island.blend --top 4
island.blend
  On disk   2.98 MB  compressed with Zstandard
  Inside    8.14 MB  before compression. All sizes below are of this kind
  Blender 5.2, 73 items, 2 that no scene needs (1.07 MB), 2 missing files

     Size   Share  Items  Group
  5.62 MB  69.1 %     12  Meshes
  1.33 MB  16.4 %      4  Pictures and clips
   435 kB   5.3 %     29  Windows, tools, file
   423 kB   5.2 %      2  Animation and shape keys
   152 kB   1.9 %      7  Materials and nodes
  91.4 kB   1.1 %      2  Sounds, fonts, texts
  83.3 kB   1.0 %     17  Scenes and objects

     Size   Share   On disk  Type    Name
  3.75 MB  46.1 %  ~1.19 MB  Mesh    Island             28,900 vertices
  1.03 MB  12.7 %   ~748 kB  Image   Sky                4096 x 2048, packed PNG
   978 kB  12.0 %   ~282 kB  Mesh    Island, first try  10,000 vertices, fake user only
   263 kB   3.2 %   ~138 kB  Action  Round the island   3,606 keyframes
  ~ is an estimate: a compressed file is compressed as a whole, not item by item.
  69 more, --all lists them.
```

All four print JSON with `--json`.

### Limits for a project

`bweigh init` writes a `blendweigh.toml`, and `bweigh check` fails when a file goes over it:

```toml
[budget]
max_file_size = "100 MB"   # on disk, as Git and other people see it
max_unused = "1 MB"        # data that no scene needs, before compression
max_missing = 0            # linked files that are not there

# Later overrides win. "off" lifts a limit.
[[override]]
files = ["characters/**"]
max_file_size = "300 MB"
max_vertices = 500_000     # of one mesh
```

The other limits are `max_inside`, `max_item`, `max_packed` and `max_image`. A misspelled name is an error. In a pull request:

```yaml
- uses: actions/checkout@v4
  with:
    lfs: true
- run: cargo install --git https://github.com/diellirexhaj/blendweigh blendweigh-cli
- run: bweigh check --github
```

`--github` marks the files in the pull request. `bweigh diff old.blend new.blend --markdown` writes a table for a comment, and `--max-growth 10` fails when the file grew by more than 10 %.

| Exit code | |
| --: | --- |
| 0 | fine |
| 1 | over a limit, or grew more than allowed |
| 2 | wrong use, or a file that cannot be read |

## How the numbers are made

**Two sizes, always both.** *On disk* is the file as your computer shows it. *Before compression* is what Blender wrote before it was packed together. Since 3.0 Blender can compress with Zstandard, before that it used gzip, and it squeezes the file as a whole. So the size of a single item is only exact before compression, and that is what the map and the list show.

**"~ On disk" is an estimate.** While reading, Blendweigh notes how far it has come in the compressed file, piece by piece. Every item gets its share of the pieces it lies in. For large items that is close, for small ones it is rough.

**"Needed by a scene"** follows the links in the file, starting at its scenes and windows. Blender itself throws away what has no user at all when it saves, so what you find here is mostly kept by a fake user, or by something else that no scene needs. Scripts and drivers can use items by name. That cannot be seen, so look before you delete.

**"Up to ... less"** is the size of the data that would go, before compression. Tips can overlap, so do not add them up.

1 kB is 1000 bytes, 1 MB is 1000 kB.

## How well it works

- **All bytes are counted.** The tests check that the items, the file header and the ends of blocks add up to the size of the file, byte by byte.
- **Test files with known contents**, made in Blender 5.2: names, types, vertices, packed files, fake users and links have to come out exactly as they were put in.
- **Older layouts** (32-bit, big-endian, the block headers before 5.0, gzip) are tested with files made by hand from the format's rules, **not** with files from those old versions of Blender.
- **Damaged files:** thousands of cut and broken files are read in every test run. The program has to answer with an error or with what is left, and never crash. Memory and unpacked size have limits, so a small file cannot fill your computer.
- **Speed:** a file of 1.07 GB with 40,000 items takes 0.9 seconds and 65 MB of memory. The same file compressed to 408 MB takes 1.3 seconds and 90 MB (Ryzen 5 5500, 6 cores, file already in the memory of Windows).

### Not tested yet

- **Files that an older Blender really wrote.** If one goes wrong, please open an issue and say which version it is from.
- **Linux and macOS by hand.** The automatic tests run there, on Linux with the window on a virtual screen, but nobody has used the program there.
- **Choosing a file in the *Open files* window by hand.** The window opens. Files that are dropped on the program or named on the command line are tested.

## What it cannot do

- **Make the file smaller.** It only reads. You do the steps in Blender, where you can see what happens.
- **Say the exact compressed size of one item.** There is no such number, see above.
- **Look into linked libraries.** It says whether they are there. Open them on their own.
- **Check caches of geometry nodes on disk.** Other caches are looked for.
- **Look for files on a network path** (`\\server\...`). They are listed, but not searched for, because a server that does not answer would stop everything.

## Other tools

- **In Blender:** *File > Clean Up > Purge Unused Data* and *Manage Unused Data* find what has no user, and the *Blender File* view of the Outliner lists everything, without sizes.
- **Add-ons** run inside Blender, so they can also change things. Blendweigh is for files that you do not want to open, for whole folders, for comparing, and for CI.

## How it is built

| Crate | What is in it |
| --- | --- |
| `engine` | reading, unpacking, weighing, tips, comparing, folders, limits. No window, no `unsafe` |
| `cli` | `bweigh` |
| `ui` | the window, with [egui](https://github.com/emilk/egui) |
| `app` | `blendweigh` |

Every .blend file carries a description of its own data types. Blendweigh reads that instead of guessing, which is why it can handle versions it has never seen. `cargo test --workspace` runs all tests. The test files and the example are made by `tools/fixtures.py` and `tools/example.py` in Blender.

## License

MIT. The fonts are Inter, under the SIL Open Font License, and Hack, which comes with egui. The licences of all packages inside the programs are in [THIRD-PARTY.md](THIRD-PARTY.md). Blender is a trademark of the Blender Foundation, which has nothing to do with this project.
