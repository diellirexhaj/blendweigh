//! What a block is, from the pointer that leads to it. The names are those a person knows from
//! Blender's window where there is one, and Blender's own name for the type otherwise.

use crate::dna::{Dna, Pointer, Struct};
use crate::kinds::Kind;
use crate::weigh::Part;
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Label {
    what: String,
    name: String,
    /// Whether everything behind it is a part of it
    holds: bool,
}

impl Label {
    pub fn plain(what: &str) -> Self {
        Self { what: what.into(), name: String::new(), holds: false }
    }

    fn all(what: &str) -> Self {
        Self { holds: true, ..Self::plain(what) }
    }

    fn named(what: &str, name: String) -> Self {
        Self { what: what.into(), name, holds: true }
    }
}

/// Labels of one item, each once
#[derive(Default)]
pub struct Rules {
    labels: Vec<Label>,
    known: HashMap<Label, u32>,
    kind: Option<Kind>,
}

/// More names than that in one item are put together.
const MOST_NAMES: usize = 20_000;

/// Attributes that Blender itself makes, and types of data from before attributes had names
fn known_attribute(name: &str) -> Option<&'static str> {
    Some(match name {
        "position" => "Positions of vertices",
        ".edge_verts" => "Edges",
        ".corner_vert" | ".corner_edge" => "Corners of faces",
        "custom_normal" => "Custom normals",
        "material_index" => "Material of each face",
        "sharp_face" | "sharp_edge" => "Sharp edges and faces",
        ".select_vert" | ".select_edge" | ".select_poly" | ".hide_vert" | ".hide_edge" | ".hide_poly" | ".uv_select_vert" | ".uv_select_edge"
        | ".uv_select_face" => "Selected and hidden parts",
        ".sculpt_face_set" => "Face sets",
        ".sculpt_mask" => "Sculpt mask",
        "crease_edge" | "crease_vert" => "Creases",
        "handle_left" | "handle_right" | "handle_type_left" | "handle_type_right" => "Handles",
        _ => return None,
    })
}

fn attribute(name: String) -> Label {
    match known_attribute(&name) {
        Some(what) => Label::all(what),
        None => Label::named("Attribute", name),
    }
}

/// Layers from before Blender 3.5, by the type of what they point to
fn layer(name: String, target: Option<&Struct>) -> Label {
    if let Some(what) = known_attribute(&name) {
        return Label::all(what);
    }
    match target.map_or("", |t| t.name.as_str()) {
        "MLoopUV" | "MTFace" | "MTexPoly" | "vec2f" => Label::named("UV map", name),
        "MLoopCol" | "MCol" | "MPropCol" => Label::named("Colours", name),
        t => match shared(t) {
            Some(what) => Label::all(what),
            None if name.is_empty() => Label::all("Layer without a name"),
            None => Label::named("Attribute", name),
        },
    }
}

/// Types that mean the same wherever they are
fn shared(target: &str) -> Option<&'static str> {
    Some(match target {
        "MDeformVert" | "MDeformWeight" => "Vertex weights",
        "bDeformGroup" => "Names of vertex groups",
        "MDisps" => "Multires details",
        "GridPaintMask" => "Multires mask",
        "MVert" => "Positions of vertices",
        "MEdge" => "Edges",
        "MLoop" => "Corners of faces",
        "MPoly" => "Faces",
        "MFace" => "Faces from before 2.63",
        "MSelect" => "Selected and hidden parts",
        "OrigSpaceFace" | "OrigSpaceLoop" => "Original places",
        "FreestyleEdge" | "FreestyleFace" => "Freestyle marks",
        "CustomDataLayer" | "Attribute" | "AttributeArray" | "AttributeSingle" => "List of attributes",
        "PreviewImage" => "Preview picture",
        "IDProperty" | "IDPropertyUIData" => "Custom properties",
        "IDOverrideLibrary" | "IDOverrideLibraryProperty" | "IDOverrideLibraryPropertyOperation" => "Overrides of a library",
        "AssetMetaData" | "AssetTag" => "Asset data",
        "AnimData" | "NlaTrack" | "NlaStrip" | "AnimOverride" => "Links to animation",
        "ChannelDriver" | "DriverVar" => "Drivers",
        "bNodeTree"
        | "bNode"
        | "bNodeSocket"
        | "bNodeLink"
        | "bNodePanel"
        | "bNodeTreeInterfaceItem"
        | "bNodeTreeInterfaceSocket"
        | "bNodeTreeInterfacePanel" => "Nodes",
        "CurveMapping" | "CurveMapPoint" => "Falloff curves",
        "ColorBand" => "Colour ramps",
        "PointCache" | "PTCacheMem" | "PTCacheExtra" => "Simulation cache",
        "FluidsimSettings" | "FluidModifierData" | "FluidDomainSettings" => "Fluid settings",
        "ParticleSystem" => "Particle system",
        "ParticleData" | "ParticleKey" | "HairKey" => "Particles",
        "NodesModifierPackedBake" | "NodesModifierBakeFile" => "Packed bake",
        "bPose" | "bPoseChannel" => "Pose",
        "bPoseChannel_Runtime" => "Pose",
        "Bone" | "BoneCollection" | "BoneCollectionMember" | "BoneCollectionReference" => "Bones",
        "KeyBlock" => "Shape keys",
        "FCurve" | "bActionGroup" | "ActionChannelbag" | "ActionLayer" | "ActionStrip" | "ActionSlot" | "ActionStripKeyframeData" => "Channels",
        "Nurb" => "Splines",
        "BPoint" => "Points",
        "GreasePencilDrawing" | "GreasePencilDrawingBase" => "Drawings",
        "GreasePencilFrame" | "GreasePencilLayer" => "Layers and frames",
        "bGPDstroke" | "bGPDspoint" | "bGPDtriangle" => "Strokes",
        "TextLine" => "Lines of text",
        "Sequence" | "Strip" | "StripElem" | "StripData" => "Video editor",
        "ToolSettings" | "Paint" | "Sculpt" | "ImagePaintSettings" => "Tool settings",
        "MovieTrackingTrack" | "MovieTrackingMarker" | "MovieTrackingPlaneTrack" | "MovieTrackingPlaneMarker" => "Tracking marks",
        "Editing" | "SeqTimelineChannel" => "Video editor",
        "ViewLayer" | "LayerCollection" | "Base" | "CollectionObject" | "CollectionChild" => "Collections and layers",
        "ScrArea" | "ARegion" | "ScrVert" | "ScrEdge" | "Panel" | "uiList" | "ScrAreaMap" | "AssetShelfSettings" | "AssetShelf" => "Areas and panels",
        "wmKeyConfig" | "wmKeyMap" | "wmKeyMapItem" => "Shortcuts",
        _ => return None,
    })
}

impl Rules {
    pub fn begin(&mut self, kind: Kind) {
        self.labels.clear();
        self.known.clear();
        self.kind = Some(kind);
    }

    pub fn add(&mut self, mut l: Label) -> u32 {
        if self.labels.len() >= MOST_NAMES {
            l.name.clear();
        }
        if let Some(i) = self.known.get(&l) {
            return *i;
        }
        self.labels.push(l.clone());
        self.known.insert(l, self.labels.len() as u32 - 1);
        self.labels.len() as u32 - 1
    }

    /// The label of a block that nothing leads to
    pub fn lost(&mut self, s: Option<&Struct>) -> u32 {
        let l = match s {
            Some(s) => shared(&s.name).map_or_else(|| Label::plain(&s.name), Label::all),
            None => Label::plain("Other data"),
        };
        self.add(l)
    }

    pub fn part(&self, i: usize, bytes: u64, blocks: u64) -> Part {
        let l = &self.labels[i];
        Part { what: l.what.clone(), name: l.name.clone(), bytes, blocks }
    }

    /// The label of a block, from that of the block with the pointer to it.
    pub fn follow(&mut self, dna: &Dna, from: u32, pointer: Option<(&Struct, &[u8], &Pointer)>, target: Option<&Struct>, text: &dyn Fn(u64) -> String) -> u32 {
        let is = |k: &str| self.kind.is_some_and(|c| c.is(k));
        let mine = &self.labels[from as usize];
        let t = target.map_or("", |t| t.name.as_str());
        // These stand out from whatever they are in.
        let new = match t {
            "PackedFile" | "ImagePackedFile" => Some(Label::all(match () {
                _ if is("IM") => "Packed picture",
                _ if is("SO") => "Packed sound",
                _ if is("VF") => "Packed font",
                _ if is("LI") => "Packed library",
                _ => "Packed file",
            })),
            "NodesModifierPackedBake" | "PointCache" | "PTCacheMem" | "PreviewImage" | "IDProperty" => shared(t).map(Label::all),
            _ => None,
        };
        if let Some(l) = new {
            return self.add(l);
        }
        if let Some((s, e, p)) = pointer {
            let own = |path: &str| dna.text(s, e, path).unwrap_or_default();
            let far = |path: &str| dna.pointer(s, e, path).map(text).unwrap_or_default();
            let l = match (s.name.as_str(), p.path.as_str()) {
                ("Attribute", "data") => Some(attribute(far("name"))),
                ("CustomDataLayer", "data") => Some(layer(own("name"), target)),
                ("KeyBlock", "data") => Some(Label::named("Shape key", own("name"))),
                ("FCurve", "bezt" | "fpt") => Some(Label::named("Keyframes", far("rna_path"))),
                ("Mesh", "poly_offset_indices") => Some(Label::all("Faces")),
                ("CurvesGeometry", _) | ("Curves", "geometry.curve_offsets") => Some(Label::all("Strands")),
                _ => None,
            };
            if let Some(l) = l {
                return self.add(l);
            }
        }
        if mine.holds {
            return from;
        }
        // A modifier with everything that it stores
        if let Some(m) = target.filter(|t| t.fields.first().is_some_and(|f| f.kind == "ModifierData" && !f.pointer)) {
            let name = m.name.strip_suffix("ModifierData").unwrap_or(&m.name).to_string();
            return self.add(Label::named("Modifier", name));
        }
        if let Some(what) = shared(t) {
            return self.add(Label::all(what));
        }
        match (target, pointer) {
            (None, Some((_, _, p))) => self.add(Label::named("Other data", p.path.clone())),
            (None, None) => from,
            (Some(t), _) => self.add(Label::plain(&t.name)),
        }
    }
}
