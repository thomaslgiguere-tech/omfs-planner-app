"""The guide workshop of the add-on, run without a window on the inputs of `parite_guide` (crates/plan/examples).

blender -b --factory-startup --python blender_guide.py -- <folder> coque|pieces
The add-on is only read (../omfs-planner); its own functions make every part."""
import json
import os
import sys

sys.dont_write_bytecode = True
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "..", "..", "omfs-planner", "extension"))
import bpy
import numpy as np
from mathutils import Matrix, Vector

import omfs_planner
from omfs_planner import guide_workshop as gw, landmarks, osteotomy, params, pins, reference_frame, screws, sleeves, trim

folder, what = sys.argv[sys.argv.index("--") + 1:]
omfs_planner.register()


def path(name):
    return os.path.join(folder, name)


def get(name, role):
    v = np.fromfile(path(name + ".v"), np.float32).reshape(-1, 3)
    t = np.fromfile(path(name + ".t"), np.uint32).reshape(-1, 3)
    mesh = bpy.data.meshes.new(name)
    mesh.from_pydata(v.tolist(), [], t.tolist())
    mesh.update()
    obj = bpy.data.objects.new(name, mesh)
    bpy.context.scene.collection.objects.link(obj)
    obj.omfs.role = role
    return obj


def put(name, obj, evaluated=True):
    if evaluated:
        bpy.context.view_layer.update()
        mesh = obj.evaluated_get(bpy.context.evaluated_depsgraph_get()).to_mesh()
    else:
        mesh = obj.data
    mesh.calc_loop_triangles()
    v = np.empty(len(mesh.vertices) * 3, np.float32)
    mesh.vertices.foreach_get("co", v)
    m = np.array(obj.matrix_world)
    v = (v.reshape(-1, 3).astype(float) @ m[:3, :3].T + m[:3, 3]).astype(np.float32)
    t = np.empty(len(mesh.loop_triangles) * 3, np.int32)
    mesh.loop_triangles.foreach_get("vertices", t)
    v.tofile(path(name + ".v"))
    t.astype(np.uint32).tofile(path(name + ".t"))
    print("REF", name, len(v), "vertices", len(t) // 3, "triangles")


def said(error):
    if error:
        print("REF says:", error)


def fresh():
    """The scene again from nothing: bone, frame, foramina, cut."""
    for obj in list(bpy.data.objects):
        bpy.data.objects.remove(obj)
    scene = bpy.context.scene
    j = json.load(open(path("os.json")))
    bone = get("os", 'BONE')
    for k in ("MF_R", "MF_L"):
        landmarks.place(scene, k, Vector(j[k]))
    frame = bpy.data.objects.new("Frame", None)
    scene.collection.objects.link(frame)
    frame.omfs.role = 'REFERENCE'
    f = np.eye(4)
    f[:3, :4] = np.array(j["frame"], float).ravel().reshape(4, 3).T
    frame.matrix_world = Matrix(f.tolist())
    bpy.context.view_layer.update()
    cut = osteotomy.add_cut(scene)
    c = cut.omfs_cut
    c.source, c.see_through = bone, False
    c.below_foramina, c.profile_angle, c.frontal_angle = j["below"], np.radians(j["profile"]), np.radians(j["frontal"])
    bpy.context.view_layer.update()
    return bone


def shell():
    bone = fresh()
    context = bpy.context
    gw.props(context).source = bone
    said(gw.need_sculpt(context))
    bpy.ops.object.mode_set(mode='OBJECT')
    gw.write_mask(gw.current_copy(context).data, np.fromfile(path("zone"), np.uint8).astype(np.float32))
    said(gw.mask_extract(context))
    guide = gw.props(context).guide
    print("REF modifiers", [(m.name, m.type) for m in guide.modifiers])
    put("empreinte", guide, evaluated=False)
    put("coque_brute", guide)
    said(gw.smooth_outside(context))
    put("coque", guide)


def pieces():
    j = json.load(open(path("clics.json")))
    V = Vector
    for name in ("trait_dessus", "trait_dessous", "manchons", "trous", "coupe", "renfort", "pins", "complet"):
        bone = fresh()
        context, scene = bpy.context, bpy.context.scene
        guide = get("coque", 'GUIDE')
        guide.name = "Guide"
        cap = get("chape", 'OTHER')
        cap.name = "Chape"
        gw.workshop_collection(scene)
        gw.props(context).guide = guide
        gw.make_active(context, guide)
        settings = scene.omfs_pins
        settings.cap = cap if name == "complet" else None
        settings.braces = False
        every = name == "complet"
        if name == "manchons" or every:
            for s in j["screws"]:
                screw = screws.add_screw(scene, V(s["a"]), bone.name, V(s["b"]), bone.name)
                for kind in ("TUBE", "BORE"):
                    obj = sleeves.add_sleeve(context, guide, kind, screw, s["t"])
                    sleeves.add_boolean(guide, obj, sleeves.SLEEVES[kind][3])
        if name == "trous" or every:
            for h in j["holes"]:
                sleeves.add_fixation_hole(context, guide, V(h["at"]), V(h["n"]))
            sleeves.add_irrigation_hole(context, guide, *(V(p) for p in j["water"]))
        gw.make_active(context, guide)
        if name == "coupe":
            t = j["trim"]
            a, b, view = V(t["a"]), V(t["b"]), V(t["view"])
            trim.start_cut(context, guide, (a + b) / 2, b - a, (b - a).cross(view))
        if name == "renfort":
            settings.reinforce_diameter = 5.0
            a, b = j["bar"]
            part = pins.add_reinforcement(scene, guide, V(a["at"]), V(b["at"]), V(a["n"]), V(b["n"]))
            said(part["omfs_warning"])
        if name.startswith("trait") or name == "pins" or every:
            said(gw.cut_edge(name == "trait_dessus")(context))
        context.view_layer.update()
        if name == "pins" or every:
            for p in j["pins"]:
                foot = pins.guide_start(scene, guide, V(p["at"]), V(p["n"])) + V(p["slid"])
                site = pins.add_site(scene, guide, foot)
                context.view_layer.update()
                print("REF", site if isinstance(site, str) else (site.name, tuple(round(x, 4) for x in site.matrix_world.translation), site.omfs_pin.has_stem))
        if every:
            for site, a in zip(pins.sites(scene), j["arms"]):
                said(pins.set_arm(scene, site, cap, V(a["at"]), V(a["n"])))
            context.view_layer.update()
            for r in j["rests"]:
                site = pins.nearest_arm(scene, V(r))
                said(pins.set_rest(scene, site, bone, V(r)))
            settings.braces = True
            said(pins.build_all(scene))
        context.view_layer.update()
        report, error = sleeves.mega_boolean(context)
        print("REF", name, report or error)
        put(name, guide)
        if every:
            put("complet_chape", cap)


{"coque": shell, "pieces": pieces}[what]()
