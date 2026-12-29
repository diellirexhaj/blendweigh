//! What can be done in Blender to make a file smaller. The names of the menus are those of
//! Blender 5.2. Nothing here is ever done by this program.

use crate::source::Packing;
use crate::text::{count, many, size};
use crate::weigh::{Item, Report, State};
use serde::Serialize;
use std::collections::BTreeMap;

/// What a tip is about. Tips on the same matter are put together for the whole file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum About {
    Compression,
    Unused,
    Kept,
    Window,
    Copy,
    Large,
    Wav,
    Packed,
    Repeats,
    SameKeys,
    Multires,
    Weights,
    Normals,
    Attributes,
    Faces,
    Keys,
    Keyframes,
    Cache,
    Bake,
    Preview,
}

impl About {
    /// For several items at once
    fn together(self) -> &'static str {
        match self {
            About::Compression => "are not compressed",
            About::Unused => "are used by nothing",
            About::Kept => "are only kept by a fake user",
            About::Window => "are only open in an editor",
            About::Copy => "are exact copies of others",
            About::Large => "have more than 4,096 pixels on a side",
            About::Wav => "are sounds without compression",
            About::Packed => "are packed into the file",
            About::Repeats => "have UV maps or attributes that are exact copies of each other",
            About::SameKeys => "have shape keys that are the same as others",
            About::Multires => "have multires details",
            About::Weights => "have many vertex weights",
            About::Normals => "have custom normals, which often come with an import",
            About::Attributes => "have many attributes and UV maps",
            About::Faces => "have more than 100,000 faces",
            About::Keys => "are sets of shape keys. Each key stores all points",
            About::Keyframes => "look like baked animations or motion capture",
            About::Cache => "hold a baked simulation",
            About::Bake => "hold a bake of geometry nodes",
            About::Preview => "have a large preview picture",
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Tip {
    #[serde(skip)]
    pub about: About,
    /// What is the matter
    pub what: String,
    /// What to do in Blender
    pub how: String,
    /// Bytes before compression that would go, if that can be known
    #[serde(skip_serializing_if = "Option::is_none")]
    pub saves: Option<u64>,
    /// The items it is about, largest first
    #[serde(skip)]
    pub items: Vec<usize>,
}

fn tip(about: About, what: String, how: &str, saves: Option<u64>) -> Tip {
    Tip { about, what, how: how.into(), saves, items: Vec::new() }
}

const PURGE: &str = "File > Clean Up > Purge Unused Data, then save.";
const UNKEEP: &str = "File > Clean Up > Manage Unused Data: take the fake user away from what you do not need. Then Purge Unused Data and save.";
const UNPACK: &str = "File > External Data > Unpack Resources puts packed files next to the .blend file, then save. Only this file gets smaller, the project as a whole does not. Pass the files on together from then on.";

fn part(i: &Item, what: &str) -> u64 {
    i.parts.iter().filter(|p| p.what == what).map(|p| p.bytes).sum()
}

/// Bytes below which a tip is not worth the time of the reader
const SMALL: u64 = 50_000;

pub fn for_item(r: &Report, n: usize) -> Vec<Tip> {
    let i = &r.items[n];
    let mut out = Vec::new();
    if i.is_linked() {
        return out;
    }
    let is = |c: &str| i.kind.is(c);
    match i.state {
        State::Unused => out.push(tip(
            About::Unused,
            "Nothing uses it.".into(),
            &format!("Blender drops it when you save, open and save the file again. At once: {PURGE}"),
            Some(i.bytes),
        )),
        State::Kept if i.fake_user => {
            out.push(tip(About::Kept, "No scene uses it. It is only there because it has a fake user.".into(), UNKEEP, Some(i.bytes)))
        }
        State::Kept => {
            let by = i.used_by.iter().map(|u| &r.items[*u as usize]).find(|u| u.state == State::Kept);
            let by = by.map_or(String::new(), |b| format!(" It is needed by {:?}, which is only kept by a fake user.", b.name));
            out.push(tip(About::Kept, format!("No scene uses it.{by}"), UNKEEP, Some(i.bytes)));
        }
        State::Window => out.push(tip(
            About::Window,
            "No scene uses it, it is only open in an editor.".into(),
            &format!("Unlink it in that editor with the X next to its name. {PURGE}"),
            Some(i.bytes),
        )),
        State::Used | State::Asset => {}
    }
    if let Some(first) = i.copy_of.map(|c| &r.items[c as usize]) {
        let how = if is("ME") {
            format!(
                "Select the objects of both, the one with {:?} last. Object > Link/Transfer Data > Link Object Data lets them share it. {PURGE}",
                first.name
            )
        } else {
            format!("Outliner, display mode Blender File: right-click it, ID Data > Remap Users, choose {:?}. {PURGE}", first.name)
        };
        out.push(tip(About::Copy, format!("Its large data is an exact copy of {:?}.", first.name), &how, Some(i.bytes)));
    }

    let packed: u64 = i.packed.iter().map(|p| p.bytes).sum();
    if packed > SMALL {
        let (w, h) = (i.number("width"), i.number("height"));
        if w.max(h) >= 4096 {
            out.push(tip(About::Large, format!("{} x {} pixels is a lot for one picture.", count(w), count(h)),
                "Image Editor: Image > Resize to half the width and height, then Image > Pack and save. That leaves about a quarter. Keep the original somewhere.",
                Some(packed / 4 * 3),
            ));
        }
        if i.packed[0].media.format == "WAV" {
            out.push(tip(
                About::Wav,
                "The sound is a WAV, which is not compressed.".into(),
                "Convert it to FLAC (no loss) or Ogg in another program, then load that file.",
                None,
            ));
        }
        out.push(tip(About::Packed, format!("{} are packed into the file.", size(packed)), UNPACK, Some(packed)));
    }

    if !i.repeats.is_empty() {
        let bytes = i.repeats.iter().map(|r| r.bytes).sum::<u64>();
        let names: Vec<_> = i.repeats.iter().take(4).map(|r| format!("{:?}", r.name)).collect();
        let more = if i.repeats.len() > 4 { format!(" and {} more", i.repeats.len() - 4) } else { String::new() };
        let r = &i.repeats[0];
        let (one, other) = if i.repeats.len() == 1 { ("is an exact copy", "it") } else { ("are exact copies", "them") };
        let of = if i.repeats.iter().all(|x| x.of == r.of) { format!(" of {:?}", r.of) } else { " of others in it".into() };
        let how = if is("KE") {
            format!(
                "Properties > Data > Shape Keys: a key that is the same as another one changes nothing of its own. Remove {other}, unless an animation needs {other}."
            )
        } else {
            format!("Properties > Data, UV Maps or Attributes: remove {other}, unless a material or a modifier asks for {other} by name.")
        };
        out.push(tip(if is("KE") { About::SameKeys } else { About::Repeats }, format!("{}{more} {one}{of}.", names.join(", ")), &how, Some(bytes)));
    }

    if is("ME") {
        let (vertices, faces, weights) = (i.number("vertices"), i.number("faces"), i.number("weights"));
        if faces >= 100_000 {
            out.push(tip(About::Faces, format!("{} faces are a lot for one mesh.", count(faces)),
                "Add a Decimate modifier, lower the ratio until you see a difference, and apply it. If the faces come from a Subdivision Surface modifier that was applied, go back to the version before and leave the modifier on.",
                None,
            ));
        }
        let details = part(i, "Multires details") + part(i, "Multires mask");
        if details > SMALL {
            let level = i.number("multires_level");
            let what = if level > 0 {
                format!("Multires details up to level {level} take {}.", size(details))
            } else {
                format!("Multires details take {}.", size(details))
            };
            out.push(tip(About::Multires, what,
                "Modifiers > Multiresolution: set the viewport level one lower, then Subdivision > Delete Higher. Each level less leaves about a quarter. Or Generate > Save External, which moves the details to a file of their own.",
                (level > 1).then_some(details / 4 * 3),
            ));
        }
        let bytes = part(i, "Vertex weights");
        let each = weights as f64 / vertices.max(1) as f64;
        if bytes > SMALL && bytes * 6 > i.bytes && each > 1.5 {
            let (how, saves) = if each > 4.0 {
                (
                    "Object > Clean Up > Limit Total Vertex Groups keeps the strongest 4 of each vertex, which is what most games use. Then Clean Vertex Group Weights.",
                    Some(8u64.saturating_mul(weights.saturating_sub(4u64.saturating_mul(vertices))).min(bytes)),
                )
            } else {
                (
                    "Object > Clean Up > Clean Vertex Group Weights removes weights that are nearly zero. Delete vertex groups that no bone and no modifier needs.",
                    None,
                )
            };
            out.push(tip(About::Weights, format!("Vertex weights take {}, {each:.1} for each vertex.", size(bytes)), how, saves));
        }
        let normals = part(i, "Custom normals");
        if normals > SMALL && normals * 20 > i.bytes {
            out.push(tip(
                About::Normals,
                format!("Custom normals take {}. They often come with an import.", size(normals)),
                "If the mesh looks right without them: Properties > Data > Geometry Data > Clear Custom Normals Data.",
                Some(normals),
            ));
        }
        let own: Vec<_> = i.parts.iter().filter(|p| p.what == "Attribute" && !p.name.is_empty()).collect();
        let bytes: u64 = own.iter().map(|p| p.bytes).sum();
        if own.len() > 2 && bytes > SMALL && bytes * 4 > i.bytes {
            out.push(tip(
                About::Attributes,
                format!("{} attributes and UV maps take {}.", own.len(), size(bytes)),
                "Properties > Data, UV Maps, Color Attributes and Attributes: remove those that no material and no modifier needs.",
                None,
            ));
        }
    }
    if is("KE") && i.bytes > SMALL {
        let keys = i.number("shape_keys");
        out.push(tip(
            About::Keys,
            format!(
                "Each of the {} stores all {} points, also those that do not move.",
                many(keys as usize, "shape key", "shape keys"),
                count(i.number("points"))
            ),
            "Properties > Data > Shape Keys: delete those you do not need.",
            None,
        ));
    }
    if is("AC") {
        let (keys, channels) = (i.number("keyframes"), i.number("channels").max(1));
        if keys / channels >= 40 && i.bytes > SMALL {
            out.push(tip(
                About::Keyframes,
                format!("{} keyframes in {} look like a baked animation or motion capture.", count(keys), many(channels as usize, "channel", "channels")),
                "Graph Editor: select all, Key > Density > Decimate (Allowed Change) removes keyframes that hardly change the curve.",
                None,
            ));
        }
    }
    let cache = part(i, "Simulation cache");
    if cache > SMALL {
        out.push(tip(About::Cache, format!("A baked simulation takes {}.", size(cache)),
            "Physics properties > Cache: tick Disk Cache, which keeps it in a folder next to the file, or press Delete Bake and bake it again when you need it.",
            Some(cache),
        ));
    }
    let bake = part(i, "Packed bake");
    if bake > SMALL {
        out.push(tip(
            About::Bake,
            format!("A bake of geometry nodes takes {}.", size(bake)),
            "Geometry Nodes modifier > Manage > Bake: set Bake Target to Disk and bake again, or delete the bake.",
            Some(bake),
        ));
    }
    let preview = part(i, "Preview picture");
    if preview > SMALL && preview * 5 > i.bytes {
        out.push(tip(
            About::Preview,
            format!("Its preview takes {}.", size(preview)),
            "File > Data Previews > Clear Data-Block Previews, then save.",
            Some(preview),
        ));
    }
    out
}

/// The best things to do for the whole file, the largest gain first
pub fn for_file(r: &Report) -> Vec<Tip> {
    let sum = |v: &[usize]| v.iter().map(|i| r.items[*i].bytes).sum::<u64>();
    // What a tip without a known gain is likely worth, only to put them in order
    let weight = |t: &Tip| t.saves.unwrap_or_else(|| sum(&t.items) / if t.about == About::Faces { 2 } else { 4 });
    let mut groups: BTreeMap<About, Vec<Tip>> = BTreeMap::new();
    for i in r.by_size() {
        let mut tips = for_item(r, i);
        tips.iter_mut().for_each(|t| t.items = vec![i]);
        if r.items[i].copy_of.is_some() || matches!(r.items[i].state, State::Kept | State::Unused | State::Window) {
            // It can go as a whole, so nothing else about it matters.
            tips.truncate(1);
        }
        for t in tips {
            groups.entry(t.about).or_default().push(t);
        }
    }
    let mut out = Vec::new();
    for (about, mut all) in groups {
        let one = all.swap_remove(0);
        if all.is_empty() {
            let i = &r.items[one.items[0]];
            let what = match about {
                // These begin with the name of a part, so the name of the item has to come first.
                About::Unused | About::Kept | About::Window | About::Copy => format!("{} {:?}: {}", i.kind.name(), i.name, one.what),
                _ => format!("{} {:?}: {}{}", i.kind.name(), i.name, one.what[..1].to_lowercase(), &one.what[1..]),
            };
            out.push(Tip { what, ..one });
            continue;
        }
        all.push(one);
        let mut items: Vec<usize> = all.iter().flat_map(|t| t.items.clone()).collect();
        items.sort_by_key(|i| std::cmp::Reverse(r.items[*i].bytes));
        let saves = all.iter().any(|t| t.saves.is_some()).then(|| all.iter().filter_map(|t| t.saves).sum());
        let kind = r.items[items[0]].kind;
        let same = items.iter().all(|i| r.items[*i].kind == kind);
        let things = if same { kind.plural().to_lowercase() } else { "items".into() };
        let how = match about {
            About::Copy => "Let them share their data. Click one to see how.".into(),
            About::Kept => UNKEEP.into(),
            About::Repeats => {
                "Properties > Data, UV Maps or Attributes: remove the copies, unless a material or a modifier asks for them by name. Click a mesh to see which."
                    .into()
            }
            _ => all.swap_remove(0).how,
        };
        out.push(Tip { about, what: format!("{} {things} {}.", count(items.len() as u64), about.together()), how, saves, items });
    }
    out.retain(|t| weight(t) > (r.inside / 200).clamp(1000, SMALL));
    out.sort_by_key(|t| std::cmp::Reverse(weight(t)));
    if r.packing == Packing::None && r.inside > 1_000_000 {
        let how = "File > Save As: tick Compress. Saving and opening take a little longer, nothing gets lost.";
        out.insert(0, tip(About::Compression, "The file is saved without compression.".into(), how, None));
    }
    out
}
