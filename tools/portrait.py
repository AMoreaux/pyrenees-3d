"""Hérisson • portrait rig. Blender 4.3. See docs/trail.md.

Coordinates in mm, X across, Y forward, Z up. Only the four feature
collections are baked. The mannequin, lights and controls stay in Blender.
"""

import json
import struct
import sys
from math import cos, sin, tau
from pathlib import Path

import bmesh
import bpy
from mathutils import Vector

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
import renclusa as depot
from trail import cap, lathe, link, material, mm

PARTS = ("portrait", "eyes", "brows", "lips")
SKIN, SHADE, HAIR = ("b57551", 1), ("904730", 2), ("472622", 3)


def oval(name, pos, size, paint, turn=0, segments=8):
    bm = bmesh.new()
    # Explicit ring order keeps the indexed export stable between Blender
    # processes. The UV sphere operator can reorder welded seam vertices.
    x, y, z = size
    bottom = bm.verts.new(mm((0, 0, -z)))
    top = bm.verts.new(mm((0, 0, z)))
    angles = [i * tau / segments for i in range(segments)]
    prev = []
    for latitude in (-tau / 8, 0, tau / 8):
        r, h = cos(latitude), z * sin(latitude)
        row = [
            bm.verts.new(mm((x * r * cos(a), y * r * sin(a), h))) for a in angles
        ]
        for i in range(segments):
            if prev:
                bm.faces.new((prev[i - 1], prev[i], row[i], row[i - 1]))
            else:
                bm.faces.new((bottom, row[i], row[i - 1]))
        prev = row
    for i in range(segments):
        bm.faces.new((top, prev[i - 1], prev[i]))
    ob = depot.mesh(name, bm, material(paint), mm(pos))
    ob.rotation_euler.z = turn


def features():
    depot.part("portrait")
    link((0, 115, 1639), (0, 113, 1667), 12, SKIN, 6, 8)
    oval("Nez", (0, 122, 1639), (13, 13, 10), SKIN)
    for s in (-1, 1):
        oval("Aile du nez", (s * 9, 121, 1636), (7, 7, 5), SKIN, segments=6)
        oval("Narine", (s * 8, 126, 1633), (4, 3, 2), SHADE, segments=6)
        oval("Oreille", (s * 84, 0, 1646), (16, 15, 29), SKIN)
        oval("Conque", (s * 94, 6, 1647), (6, 10, 17), SHADE, s * 0.3)
        oval("Tragus", (s * 96, 11, 1641), (5, 6, 8), SKIN, segments=6)

    depot.part("eyes")
    for s in (-1, 1):
        oval("Œil", (s * 32, 109, 1663), (18, 5, 9), "f6e5cd", -s * 0.57)
        oval("Iris", (s * 30, 114, 1663), (9, 4, 10), "3c2726", -s * 0.55)
        oval("Pupille", (s * 29, 117, 1664), (5, 3, 7), "161724", -s * 0.55)
        oval("Reflet", (s * 29 - 2, 119, 1667), (2, 2, 2), "fffaf0", segments=5)
        link((s * 17, 118, 1666), (s * 31, 114, 1672), 1.5, "321e21", 2)
        link((s * 31, 114, 1672), (s * 49, 95, 1668), 2.5, "321e21", 1.5)

    depot.part("brows")
    for s in (-1, 1):
        link((s * 15, 118, 1685), (s * 34, 110, 1690), 4, HAIR, 5)
        link((s * 34, 110, 1690), (s * 53, 89, 1684), 5, HAIR, 2)

    depot.part("lips")
    oval("Lèvre inférieure", (0, 112, 1609), (13, 3, 3), SHADE)
    oval("Souffle", (0, 114, 1614), (15, 3, 3), "481f24")
    for s in (-1, 1):
        link((s * 8, 115, 1614), (s * 20, 109, 1617), 2, "481f24", 1.5)


def mannequin():
    # Bind reference from the same CC0 mesh used by the game. Keep the cap
    # separate so an artist can switch it off to inspect facial expressions.
    raw = (depot.OUT.parents[1] / "assets/runner.glb").read_bytes()
    length = struct.unpack_from("<I", raw, 12)[0]
    doc = json.loads(raw[20 : 20 + length])

    def values(index, fmt):
        accessor = doc["accessors"][index]
        view = doc["bufferViews"][accessor["bufferView"]]
        start = length + 28 + view.get("byteOffset", 0) + accessor.get("byteOffset", 0)
        step = view.get("byteStride", struct.calcsize(fmt))
        return [
            struct.unpack_from(fmt, raw, start + i * step)
            for i in range(accessor["count"])
        ]

    prim = doc["meshes"][0]["primitives"][0]
    attrib = prim["attributes"]
    points = [(x, z, y) for x, y, z in values(attrib["POSITION"], "<3f")]
    colors = values(attrib["COLOR_0"], "<4B")
    indices = [i for (i,) in values(prim["indices"], "<H")]
    for hat, name in enumerate(("Mannequin · Quaternius CC0", "Casquette")):
        depot.part(name)
        faces = []
        for a, b, c in zip(*[iter(indices)] * 3):
            if (colors[a][0] == 3 and points[a][2] > 1.7) == hat:
                faces.append((a, c, b))
        data = bpy.data.meshes.new(name)
        data.from_pydata(points, [], faces)
        data.materials.append(material("e06134" if hat else SKIN))
        data.materials.append(material("276863"))
        data.materials.append(material("1c3143"))
        if not hat:
            bm = bmesh.new()
            bm.from_mesh(data)
            # Split the shirt below its collar and at both sleeve cuffs.
            for axis, offset in [(2, 1.501), (0, -0.402), (0, 0.402), (0, -0.132), (0, 0.132)]:
                normal = Vector((0, 0, 0))
                normal[axis] = 1
                bmesh.ops.bisect_plane(
                    bm, geom=bm.verts[:] + bm.edges[:] + bm.faces[:],
                    plane_co=normal * offset, plane_no=normal, dist=0.00001,
                )
            bm.to_mesh(data)
            bm.free()
        for face in data.polygons:
            face.use_smooth = not hat
            if not hat:
                # Classify complete faces and hide the boundary under
                # the collar just as the real-time material does.
                x, _, z = face.center
                shoulder = abs(x) > 0.132 and z < 1.56
                if 1.04 < z and (z < 1.501 or shoulder) and abs(x) < 0.402:
                    face.material_index = 1
                elif 0.7 < z < 1.04 or z < 0.14:
                    face.material_index = 2
        depot.group.objects.link(bpy.data.objects.new(name, data))
    cap()
    depot.part("Col · référence")
    lathe(
        [
            (1450, 151, 127, "276863"),
            (1497, 146, 118, "276863"),
            (1530, 141, 111, "193e46"),
            (1533, 139, 109, "56b5a3"),
        ],
        n=20,
        pos=(0, -39, 0),
    )


def studio():
    scene = bpy.context.scene
    scene.render.engine = "CYCLES"
    scene.cycles.samples = 12
    scene.cycles.use_denoising = False
    scene.render.resolution_x, scene.render.resolution_y = 1200, 1000
    scene.render.resolution_percentage = 100
    scene.world = bpy.data.worlds.new("Ardoise")
    scene.world.color = (0.045, 0.078, 0.12)
    target = Vector((0, 0.05, 1.65))
    bpy.ops.object.camera_add(location=(0.44, 0.94, 1.69))
    camera = scene.camera = bpy.context.object
    camera.rotation_euler = (target - camera.location).to_track_quat("-Z", "Y").to_euler()
    camera.data.lens = 72
    for pos, power, color in [
        ((0.6, 0.9, 2.5), 27, (1, 0.84, 0.67)),
        ((-0.8, 0.8, 1.7), 15, (0.68, 0.86, 1)),
        ((0.2, -0.75, 2.1), 38, (1, 0.71, 0.42)),
    ]:
        bpy.ops.object.light_add(type="AREA", location=pos)
        light = bpy.context.object
        light.rotation_euler = (target - light.location).to_track_quat("-Z", "Y").to_euler()
        light.data.energy, light.data.color, light.data.size = power, color, 0.8
    for area in bpy.context.screen.areas:
        if area.type == "VIEW_3D":
            area.spaces.active.region_3d.view_perspective = "CAMERA"
            area.spaces.active.overlay.show_overlays = False
            area.spaces.active.shading.color_type = "MATERIAL"

    scene.frame_end = 96
    for group, height, keys in [
        ("eyes", 1.663, [(1, 1), (27, 1), (29, 0.07), (32, 1), (96, 1)]),
        ("brows", 1.687, [(1, 1), (24, 1), (48, 0.65), (72, 0.65), (96, 1)]),
        ("lips", 1.614, [(1, 1), (24, 1), (48, 2), (60, 1.4), (72, 2), (96, 1)]),
    ]:
        bpy.ops.object.empty_add(location=(0, 0, height))
        pivot = bpy.context.object
        pivot.name = "Contrôle · " + group
        pivot.empty_display_size = 0.02
        for ob in bpy.data.collections[group].objects:
            ob.parent = pivot
            ob.matrix_parent_inverse = pivot.matrix_world.inverted()
        for frame, amount in keys:
            pivot.scale.z = amount
            pivot.keyframe_insert(data_path="scale", frame=frame)


if __name__ == "__main__":
    args = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else []
    if "--bake" not in args:
        bpy.ops.wm.read_factory_settings(use_empty=True)
        features()
        mannequin()
        studio()
    bpy.context.scene.frame_set(1)
    for name in PARTS:
        depot.bake(bpy.data.collections[name])
    if "--save" in args:
        bpy.context.preferences.filepaths.save_version = 0
        bpy.ops.wm.save_as_mainfile(filepath=args[args.index("--save") + 1])
