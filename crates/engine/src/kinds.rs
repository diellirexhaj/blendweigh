//! The kinds of things in a .blend file. Blender marks each with two letters.

use serde::Serialize;

/// Kinds that belong together and share a colour
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Group {
    Meshes,
    Pictures,
    Animation,
    Objects,
    Materials,
    Shapes,
    Media,
    Rest,
}

pub const GROUPS: [Group; 8] = [Group::Meshes, Group::Pictures, Group::Animation, Group::Objects, Group::Materials, Group::Shapes, Group::Media, Group::Rest];

impl Group {
    pub fn name(self) -> &'static str {
        match self {
            Group::Meshes => "Meshes",
            Group::Pictures => "Pictures and clips",
            Group::Animation => "Animation and shape keys",
            Group::Objects => "Scenes and objects",
            Group::Materials => "Materials and nodes",
            Group::Shapes => "Other shapes",
            Group::Media => "Sounds, fonts, texts",
            Group::Rest => "Windows, tools, file",
        }
    }
}

/// Letters, name, plural, group
const KINDS: &[(&str, &str, &str, Group)] = &[
    ("ME", "Mesh", "Meshes", Group::Meshes),
    ("IM", "Image", "Images", Group::Pictures),
    ("MC", "Movie clip", "Movie clips", Group::Pictures),
    ("AC", "Action", "Actions", Group::Animation),
    ("KE", "Shape keys", "Shape keys", Group::Animation),
    ("IP", "Old animation", "Old animation", Group::Animation),
    ("SC", "Scene", "Scenes", Group::Objects),
    ("OB", "Object", "Objects", Group::Objects),
    ("GR", "Collection", "Collections", Group::Objects),
    ("CA", "Camera", "Cameras", Group::Objects),
    ("LA", "Light", "Lights", Group::Objects),
    ("LP", "Light probe", "Light probes", Group::Objects),
    ("SK", "Speaker", "Speakers", Group::Objects),
    ("WO", "World", "Worlds", Group::Materials),
    ("MA", "Material", "Materials", Group::Materials),
    ("NT", "Node group", "Node groups", Group::Materials),
    ("TE", "Texture", "Textures", Group::Materials),
    ("LS", "Line style", "Line styles", Group::Materials),
    ("PA", "Particle settings", "Particle settings", Group::Materials),
    ("SI", "Simulation", "Simulations", Group::Materials),
    ("CU", "Curve", "Curves", Group::Shapes),
    ("CV", "Hair curves", "Hair curves", Group::Shapes),
    ("PT", "Point cloud", "Point clouds", Group::Shapes),
    ("VO", "Volume", "Volumes", Group::Shapes),
    ("GP", "Grease pencil", "Grease pencils", Group::Shapes),
    ("GD", "Grease pencil (old)", "Grease pencils (old)", Group::Shapes),
    ("LT", "Lattice", "Lattices", Group::Shapes),
    ("MB", "Metaball", "Metaballs", Group::Shapes),
    ("AR", "Armature", "Armatures", Group::Shapes),
    ("MS", "Mask", "Masks", Group::Shapes),
    ("SO", "Sound", "Sounds", Group::Media),
    ("VF", "Font", "Fonts", Group::Media),
    ("TX", "Text", "Texts", Group::Media),
    ("CF", "Cache file", "Cache files", Group::Media),
    ("LI", "Library", "Libraries", Group::Media),
    ("BR", "Brush", "Brushes", Group::Rest),
    ("PL", "Palette", "Palettes", Group::Rest),
    ("PC", "Paint curve", "Paint curves", Group::Rest),
    ("SN", "Screen", "Screens", Group::Rest),
    ("SR", "Screen", "Screens", Group::Rest),
    ("WS", "Workspace", "Workspaces", Group::Rest),
    ("WM", "Window manager", "Window managers", Group::Rest),
];

/// What this program calls the parts of the file that are not data of the user
pub const FILE: &str = "file";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    /// Two letters
    Data([u8; 2]),
    /// The preview, the list of types and so on
    File,
}

impl Kind {
    fn row(self) -> Option<&'static (&'static str, &'static str, &'static str, Group)> {
        match self {
            Kind::Data(c) => KINDS.iter().find(|k| k.0.as_bytes() == c),
            Kind::File => None,
        }
    }

    pub fn code(self) -> String {
        match self {
            Kind::Data(c) => String::from_utf8_lossy(&c).into_owned(),
            Kind::File => FILE.into(),
        }
    }

    pub fn is(self, code: &str) -> bool {
        matches!(self, Kind::Data(c) if code.as_bytes() == c)
    }

    pub fn name(self) -> String {
        match (self, self.row()) {
            (_, Some(k)) => k.1.into(),
            (Kind::File, _) => "File".into(),
            _ => format!("Type {}", self.code()),
        }
    }

    pub fn plural(self) -> String {
        match (self, self.row()) {
            (_, Some(k)) => k.2.into(),
            (Kind::File, _) => "The file itself".into(),
            _ => format!("Type {}", self.code()),
        }
    }

    pub fn group(self) -> Group {
        self.row().map_or(Group::Rest, |k| k.3)
    }

    /// Windows and their contents. What only they use is in no scene.
    pub fn is_window(self) -> bool {
        ["WM", "WS", "SN", "SR"].iter().any(|c| self.is(c))
    }

    /// By its two letters, or by its name in any case: `ME`, `mesh`, `meshes`.
    pub fn parse(text: &str) -> Option<Self> {
        let same = |a: &str| a.eq_ignore_ascii_case(text);
        if same(FILE) {
            return Some(Kind::File);
        }
        let k = KINDS.iter().find(|k| same(k.0) || same(k.1) || same(k.2))?;
        Some(Kind::Data([k.0.as_bytes()[0], k.0.as_bytes()[1]]))
    }
}

impl Serialize for Kind {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.name().to_lowercase())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_are_found_by_letters_and_names() {
        let mesh = Kind::Data(*b"ME");
        assert!(["ME", "me", "Mesh", "MESHES"].iter().all(|t| Kind::parse(t) == Some(mesh)));
        assert_eq!((mesh.name().as_str(), mesh.group()), ("Mesh", Group::Meshes));
        assert_eq!(Kind::Data(*b"ZZ").name(), "Type ZZ");
        assert_eq!(Kind::parse("nothing"), None);
    }
}
