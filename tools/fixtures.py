"""Makes the small test files in crates/engine/tests/files with a real Blender.

    blender --background --factory-startup --python tools/fixtures.py -- FOLDER

Use a folder without a name of yours in it: Blender writes the path into every file.
"""
import math
import os
import struct
import sys
import wave

import bpy

OUT = sys.argv[sys.argv.index("--") + 1]
os.makedirs(OUT, exist_ok=True)


def at(name):
    return os.path.join(OUT, name)


def empty():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    bpy.context.preferences.filepaths.save_version = 0


def no_folders():
    """The file browser remembers the documents folder of whoever made the file."""
    for screen in bpy.data.screens:
        for area in screen.areas:
            for space in area.spaces:
                if space.type == "FILE_BROWSER" and space.params:
                    # Blender keeps what stood behind a shorter text, so it is written over first.
                    space.params.directory = b"/" * 1000
                    space.params.directory = b"//"


def save(name, compress):
    no_folders()
    bpy.ops.wm.save_as_mainfile(filepath=at(name), compress=compress, relative_remap=False)


def grid(name, n):
    """A sheet of n times n vertices."""
    m = bpy.data.meshes.new(name)
    v = [(x / n, y / n, 0.02 * math.sin(x * 0.7) * math.cos(y * 0.9)) for y in range(n) for x in range(n)]
    f = [(y * n + x, y * n + x + 1, y * n + x + n + 1, y * n + x + n) for y in range(n - 1) for x in range(n - 1)]
    m.from_pydata(v, [], f)
    return m


def put(name, data):
    o = bpy.data.objects.new(name, data)
    bpy.context.scene.collection.objects.link(o)
    return o


def picture(name, w, h, seed=1):
    im = bpy.data.images.new(name, w, h)
    s, px = seed, []
    for _ in range(w * h):
        s = (s * 1103515245 + 12345) & 0x7FFFFFFF
        px += [(s >> 8 & 255) / 255, (s >> 16 & 255) / 255, 0.5, 1.0]
    im.pixels = px
    return im


def material(name, image):
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    n = m.node_tree.nodes.new("ShaderNodeTexImage")
    n.image = image
    m.node_tree.links.new(n.outputs[0], m.node_tree.nodes[0].inputs[0])
    return m


def scene_one():
    """Known contents: see tests/real.rs."""
    empty()
    m = grid("Sheet", 40)
    m.uv_layers.new(name="UVMap")
    a = m.attributes.new("wear", "FLOAT", "POINT")
    a.data.foreach_set("value", [0.5] * len(m.vertices))
    o = put("Sheet object", m)
    im = picture("Paint", 64, 32)
    im.pack()
    m.materials.append(material("Painted", im))
    o.shape_key_add(name="Basis")
    o.shape_key_add(name="Bump").data[5].co.z = 1
    g = o.vertex_groups.new(name="All")
    g.add(range(len(m.vertices)), 0.7, "REPLACE")
    for i in range(1, 101):
        o.location = (i * 0.1, math.sin(i), 0)
        o.keyframe_insert("location", frame=i)
    o.animation_data.action.name = "Slide"
    # Used by nothing, but kept.
    k = grid("Old sheet", 30)
    k.use_fake_user = True
    # The same picture a second time, also only kept
    c = im.copy()
    c.name = "Paint copy"
    c.use_fake_user = True
    bpy.data.texts.new("Notes").write("hello\nworld\n")


scene_one()
save("plain.blend", False)
save("packed.blend", True)

# The next version of the same file: one gone, one new, one larger.
bpy.data.meshes.remove(bpy.data.meshes["Old sheet"])
put("New object", grid("New sheet", 20))
o = bpy.data.objects["Sheet object"]
for i in range(101, 201):
    o.location = (i * 0.1, 0, 0)
    o.keyframe_insert("location", frame=i)
save("next.blend", True)

# A file whose linked files are gone: a library, a picture, a sound, a set of tiles. One picture is there.
empty()
put("Shared object", grid("Shared", 6))
save("lib_gone.blend", True)
empty()
with bpy.data.libraries.load(at("lib_gone.blend"), link=True, relative=True) as (src, dst):
    dst.objects = ["Shared object"]
bpy.context.scene.collection.objects.link(dst.objects[0])
bpy.context.scene.collection.objects.link(bpy.data.objects.new("Holder", None))
for name in ("here.png", "gone.png"):
    im = picture(name, 8, 8)
    im.filepath_raw, im.file_format = at(name), "PNG"
    im.save()
    bpy.data.images.remove(im)
    im = bpy.data.images.load(at(name))
    im.filepath = "//" + name
    im.use_fake_user = True
with wave.open(at("gone.wav"), "wb") as w:
    w.setnchannels(1), w.setsampwidth(2), w.setframerate(8000)
    w.writeframes(b"".join(struct.pack("<h", i % 99) for i in range(800)))
s = bpy.data.sounds.load(at("gone.wav"))
s.filepath = "//gone.wav"
s.use_fake_user = True
bpy.data.libraries[0].filepath = "//lib_gone.blend"
save("links.blend", True)
for name in ("lib_gone.blend", "gone.png", "gone.wav"):
    os.remove(at(name))

# Several kinds of data that tend to be large
empty()
bpy.ops.object.armature_add()
cu = bpy.data.curves.new("Wire", "CURVE")
sp = cu.splines.new("BEZIER")
sp.bezier_points.add(49)
put("Wire object", cu)
v = grid("Sculpt", 8)
o = put("Sculpt object", v)
bpy.context.view_layer.objects.active = o
o.select_set(True)
md = o.modifiers.new("Multires", "MULTIRES")
for _ in range(3):
    bpy.ops.object.multires_subdivide(modifier="Multires")
with wave.open(at("tone.wav"), "wb") as w:
    w.setnchannels(1), w.setsampwidth(2), w.setframerate(8000)
    w.writeframes(b"".join(struct.pack("<h", int(9000 * math.sin(i / 5))) for i in range(8000)))
s = bpy.data.sounds.load(at("tone.wav"))
s.pack()
s.use_fake_user = True
os.remove(at("tone.wav"))
h = bpy.data.hair_curves.new("Fur")
h.add_curves([8] * 30)
put("Fur object", h)
p = bpy.data.pointclouds.new("Dust") if hasattr(bpy.data.pointclouds, "new") else None
if p:
    p.resize(500)
    put("Dust object", p)
save("kinds.blend", True)
home = os.path.basename(os.path.expanduser("~")).lower().encode() + b"\\"
for name in os.listdir(OUT):
    if name.endswith(".blend"):
        bpy.ops.wm.open_mainfile(filepath=at(name))
        plain = at(name) + ".check"
        bpy.ops.wm.save_as_mainfile(filepath=plain, compress=False, copy=True)
        with open(plain, "rb") as f:
            assert home not in f.read().lower(), name + " names a folder of this computer"
        os.remove(plain)
print("DONE", sorted((f, os.path.getsize(at(f))) for f in os.listdir(OUT)))
