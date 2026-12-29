"""Makes the two files behind "Try the example": an island that is larger than it has to be, and the
same island after some cleaning.

    blender --background --factory-startup --python tools/example.py -- FOLDER

Use a folder without a name of yours in it: Blender writes the path into every file.
"""
import math
import os
import struct
import sys
import wave

import bpy
import numpy as np
import zstandard

OUT = sys.argv[sys.argv.index("--") + 1]
os.makedirs(OUT, exist_ok=True)
rng = np.random.default_rng(7)


def at(name):
    return os.path.join(OUT, name)


def smooth(u, v, seed, steps=5):
    """Soft noise between -1 and 1, made of waves."""
    r = np.random.default_rng(seed)
    out = np.zeros_like(u)
    for i in range(steps):
        for _ in range(4):
            a, p, f = r.uniform(0, 6.283), r.uniform(0, 6.283), 2.2 * 1.9**i
            out += np.sin((u * math.cos(a) + v * math.sin(a)) * f + p) / (4 * 1.7**i)
    return out


def sheet(name, n, m, points, uv=True, closed=False):
    """A mesh from n times m points."""
    me = bpy.data.meshes.new(name)
    i = np.arange(n * m).reshape(m, n)
    a, b = i[:-1, :], i[1:, :]
    if closed:
        a, b = np.c_[a, a[:, :1]], np.c_[b, b[:, :1]]
    f = np.stack([a[:, :-1], a[:, 1:], b[:, 1:], b[:, :-1]], -1).reshape(-1, 4)
    me.from_pydata(np.round(points.reshape(-1, 3), 3).tolist(), [], f.tolist())
    if uv:
        k = np.array([(me.vertices[v].co.x, me.vertices[v].co.y) for v in f.reshape(-1)]) / 12 + 0.5
        me.uv_layers.new(name="UVMap").data.foreach_set("uv", k.astype("f4").reshape(-1))
    for p in me.polygons:
        p.use_smooth = True
    return me


def put(name, data, place=(0, 0, 0)):
    o = bpy.data.objects.new(name, data)
    o.location = place
    bpy.context.scene.collection.objects.link(o)
    return o


def turned(name, radii, n=48):
    """A body from circles: pairs of a height and a radius."""
    a = np.linspace(0, 2 * math.pi, n, endpoint=False)
    p = np.array([[(r * math.cos(t), r * math.sin(t), z) for t in a] for z, r in radii])
    return sheet(name, n, len(radii), p, uv=False, closed=True)


def picture(name, rgb):
    h, w, _ = rgb.shape
    im = bpy.data.images.new(name, w, h)
    px = np.ones((h, w, 4), "f4")
    px[..., :3] = np.round(np.clip(rgb, 0, 1) * 47) / 47
    im.pixels.foreach_set(px.reshape(-1))
    im.pack()
    return im


def material(name, colour, im=None, into="Base Color"):
    m = bpy.data.materials.new(name)
    b = next(n for n in m.node_tree.nodes if n.type == "BSDF_PRINCIPLED")
    b.inputs["Base Color"].default_value = (*colour, 1)
    if im:
        t = m.node_tree.nodes.new("ShaderNodeTexImage")
        t.image = im
        m.node_tree.links.new(t.outputs[0], b.inputs[into])
    m.diffuse_color = (*colour, 1)
    return m


def island(n, seed=3):
    x, y = np.meshgrid(np.linspace(-6, 6, n), np.linspace(-6, 6, n))
    d = np.sqrt(x**2 + y**2)
    z = 2.4 * np.exp(-((d / 3.2) ** 2)) - 0.75 + 0.3 * smooth(x / 3, y / 3, seed) * np.exp(-((d / 4.5) ** 4))
    return np.stack([x, y, z], -1)


def ground(w, h, seed, a, b):
    u, v = np.meshgrid(np.linspace(0, 9, w), np.linspace(0, 9 * h / w, h))
    k = 0.5 + 0.5 * smooth(u, v, seed, 6)[..., None]
    return np.array(a) * k + np.array(b) * (1 - k)


def sky(w, h):
    v = np.linspace(0, 1, h)[:, None, None]
    u, t = np.meshgrid(np.linspace(0, 12, w), np.linspace(0, 6, h))
    clouds = np.clip(smooth(u, t, 21, 4), 0, 1)[..., None]
    return np.array([0.75, 0.84, 0.92]) * (1 - v) + np.array([0.2, 0.42, 0.75]) * v + 0.35 * clouds


def no_folders():
    """The file browser remembers the documents folder of whoever made the file."""
    for screen in bpy.data.screens:
        for area in screen.areas:
            for space in area.spaces:
                if space.type == "FILE_BROWSER" and space.params:
                    # Blender keeps what stood behind a shorter text, so it is written over first.
                    space.params.directory = b"/" * 1000
                    space.params.directory = b"//"


def build(small):
    bpy.ops.wm.read_factory_settings(use_empty=True)
    bpy.context.preferences.filepaths.save_version = 0
    scene = bpy.context.scene

    rock = picture("Rock colour", ground(512, 512, 5, (0.34, 0.33, 0.3), (0.62, 0.58, 0.5)))
    land = put("Island", sheet("Island", 170, 170, island(170)))
    land.data.materials.append(material("Rock", (0.45, 0.42, 0.36), rock))
    if not small:
        extra = land.data.uv_layers.new(name="UVMap.001")
        uv = np.empty(len(land.data.loops) * 2, "f4")
        land.data.uv_layers["UVMap"].data.foreach_get("uv", uv)
        extra.data.foreach_set("uv", uv)
    sand = bpy.data.images.new("Sand", 8, 8)
    sand.source = "FILE"
    sand.filepath = "//textures/sand.png"
    water = put("Water", sheet("Water", 24, 24, island(24) * [2, 2, 0]), (0, 0, -0.35))
    water.data.materials.append(material("Water", (0.08, 0.3, 0.42), sand, "Roughness"))

    n = 96 if small else 64
    tower = put("Lighthouse", turned("Lighthouse", [(z / 24 * 3.2, 0.42 - 0.17 * z / 24) for z in range(25)], n), (0.1, 0.1, 1.3))
    tower.data.materials.append(material("White paint", (0.9, 0.89, 0.85)))
    lamp = put("Lamp room", turned("Lamp room", [(0, 0.36), (0.05, 0.36), (0.06, 0.22), (0.4, 0.22), (0.41, 0.3), (0.7, 0.02)]), (0.1, 0.1, 4.5))
    lamp.data.materials.append(material("Red paint", (0.62, 0.12, 0.09)))

    # Boulders. In the large version each has its own copy of the same stone.
    a, b = np.meshgrid(np.linspace(0, 2 * math.pi, 40, endpoint=False), np.linspace(0.02, math.pi - 0.02, 30))
    k = 0.4 + 0.07 * smooth(np.cos(a) * np.sin(b) * 2, np.sin(a) * np.sin(b) * 2 + np.cos(b), 11)
    stone = sheet("Boulder", 40, 30, np.stack([k * np.cos(a) * np.sin(b), k * np.sin(a) * np.sin(b), 0.7 * k * np.cos(b)], -1), closed=True)
    grey = picture("Rock colour.001", ground(512, 512, 5, (0.34, 0.33, 0.3), (0.62, 0.58, 0.5))) if not small else rock
    stone.materials.append(material("Boulder", (0.4, 0.38, 0.35), grey))
    for i, (x, y) in enumerate([(2.6, -2.1), (-2.9, -1.6), (3.1, 1.4), (-1.4, 3.0), (0.6, -3.3)]):
        name = "Boulder" + (f".{i:03}" if i else "")
        put(name, stone if small or i == 0 else stone.copy(), (x, y, -0.25)).scale = [0.7 + 0.2 * i] * 3

    # The flag moves with shape keys.
    x, y = np.meshgrid(np.linspace(0, 1.1, 34), np.linspace(0, 0.6, 20))
    flag = put("Flag", sheet("Flag", 34, 20, np.stack([x, 0 * x, y], -1)), (0.1, 0.1, 5.3))
    flag.data.materials.append(bpy.data.materials["Red paint"])
    flag.shape_key_add(name="Basis")
    for i in range(6 if small else 18):
        key = flag.shape_key_add(name=f"Wind {i + 1:02}")
        co = np.stack([x, 0.16 * x * np.sin(5 * x - i * 0.7), y], -1).reshape(-1)
        key.data.foreach_set("co", co.astype("f4"))

    # The boat goes round the island, with a key for every frame.
    p = np.array([[(0.42 * math.sin(math.pi * u) ** 0.6 * math.cos(math.pi * v), 1.5 * (u - 0.5), -0.3 * math.sin(math.pi * v)) for v in np.linspace(0, 1, 14)] for u in np.linspace(0, 1, 30)])
    boat = put("Boat", sheet("Boat", 14, 30, p))
    boat.data.materials.append(material("Wood", (0.33, 0.2, 0.11)))
    for i in range(0, 601, 20 if small else 1):
        t = i / 600 * 2 * math.pi
        boat.location = (5 * math.cos(t), 5 * math.sin(t), -0.28 + 0.04 * math.sin(9 * t))
        boat.rotation_euler = (0.06 * math.sin(7 * t), 0.05 * math.cos(8 * t), t)
        boat.keyframe_insert("location", frame=i + 1)
        boat.keyframe_insert("rotation_euler", frame=i + 1)
    boat.animation_data.action.name = "Round the island"
    scene.frame_end = 601
    scene.frame_set(505)

    w = bpy.data.worlds.new("Sky")
    scene.world = w
    t = w.node_tree.nodes.new("ShaderNodeTexEnvironment")
    t.image = picture("Sky", sky(1024, 512) if small else sky(4096, 2048))
    w.node_tree.links.new(t.outputs[0], next(n for n in w.node_tree.nodes if n.type == "BACKGROUND").inputs[0])

    if small:
        planks = [sheet("Pier", 60, 8, np.stack(np.meshgrid(np.linspace(0, 3, 60), np.linspace(0, 0.5, 8)) + (np.zeros((8, 60)),), -1))]
        put("Pier", planks[0], (3.4, -0.4, -0.1)).data.materials.append(bpy.data.materials["Wood"])
    else:
        old = sheet("Island, first try", 100, 100, island(100, 9))
        old.use_fake_user = True
        t = np.arange(22050 * 2) / 22050
        s = smooth(t * 60, t * 11, 31, 6) * (0.5 + 0.4 * np.sin(t * 3.1))
        with wave.open(at("waves.wav"), "wb") as f:
            f.setnchannels(1), f.setsampwidth(2), f.setframerate(22050)
            f.writeframes((np.round(s * 60) * 256).astype("<i2").tobytes())
        so = bpy.data.sounds.load(at("waves.wav"))
        so.pack()
        so.filepath = "//waves.wav"
        so.use_fake_user = True
        os.remove(at("waves.wav"))

    # Objects from a file that is gone
    bpy.data.libraries.write(at("props.blend"), {bpy.data.objects["Lamp room"]}, fake_user=False)
    with bpy.data.libraries.load(at("props.blend"), link=True) as (src, dst):
        dst.objects = src.objects
    bpy.data.libraries[0].filepath = "//props/props.blend"
    dst.objects[0].location = (0, 0, 0)
    scene.collection.objects.link(dst.objects[0])
    os.remove(at("props.blend"))

    c = put("Camera", bpy.data.cameras.new("Camera"), (9.5, -10.5, 5.2))
    c.rotation_euler = (1.21, 0, 0.735)
    c.data.lens = 34
    scene.camera = c
    sun = put("Sun", bpy.data.lights.new("Sun", "SUN"), (4, -6, 9))
    sun.rotation_euler = (0.7, 0.25, 0.4)
    sun.data.energy = 3


def look():
    """A small picture of the scene, rows from the bottom. Without a window, Blender puts a cube into every file."""
    scene = bpy.context.scene
    r = scene.render
    r.engine = "BLENDER_EEVEE"
    r.resolution_x = r.resolution_y = 128
    r.film_transparent = False
    r.image_settings.file_format = "PNG"
    r.filepath = at("look.png")
    bpy.ops.render.render(write_still=True)
    im = bpy.data.images.load(at("look.png"))
    px = np.empty(128 * 128 * 4, "f4")
    im.pixels.foreach_get(px)
    for x in [im, *(i for i in bpy.data.images if i.type == "RENDER_RESULT")]:
        bpy.data.images.remove(x)
    os.remove(at("look.png"))
    r.resolution_x, r.resolution_y, r.filepath = 1920, 1080, "//"
    return np.round(px * 255).astype("u1").tobytes()


def compressed(data):
    """The way Blender does it: Zstandard in frames of one megabyte, and a table of them at the end."""
    out, table = b"", b""
    for i in range(0, len(data), 1 << 20):
        part = data[i : i + (1 << 20)]
        z = zstandard.compress(part, 3)
        out += z
        table += struct.pack("<II", len(z), len(part))
    return out + struct.pack("<II", 0x184D2A5E, len(table) + 9) + table + struct.pack("<IBI", len(table) // 8, 0, 0x8F92EAB1)


for name, small in [("island.blend", False), ("island-smaller.blend", True)]:
    build(small)
    bpy.context.scene.name = "Island"
    no_folders()
    pixels = look()
    bpy.ops.wm.save_as_mainfile(filepath=at(name), compress=False, relative_remap=False)
    with open(at(name), "rb") as f:
        data = f.read()
    assert os.path.basename(os.path.expanduser("~")).lower().encode() + b"\\" not in data.lower(), name + " names a folder of this computer"
    place = data.index(struct.pack("<II", 128, 128), data.index(b"TEST")) + 8
    data = data[:place] + pixels + data[place + len(pixels) :]
    with open(at(name), "wb") as f:
        f.write(compressed(data))
    # Blender has to be able to read what was written here.
    bpy.ops.wm.open_mainfile(filepath=at(name))
    print("DONE", name, os.path.getsize(at(name)), len(bpy.data.objects))
