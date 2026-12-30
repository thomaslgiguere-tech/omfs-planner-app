"""The add-on's own swap on the shapes written by `cargo run --example parite_swap`. Its code is only read.
Blender -b --factory-startup --python blender_swap.py -- <folder> <folder that holds object_creator_modificator>"""
import json, sys
sys.dont_write_bytecode = True
import bpy, numpy as np
from mathutils import Matrix
folder, addons = sys.argv[sys.argv.index("--") + 1:]
sys.path.insert(0, addons)
from object_creator_modificator import core, swap


def load(name):
    bpy.ops.wm.stl_import(filepath=f"{folder}/{name}.stl", global_scale=1, use_scene_unit=False, forward_axis='Y', up_axis='Z')
    return bpy.context.object.data


def save(mesh, name):
    obj = bpy.data.objects.new(name, mesh)
    bpy.context.scene.collection.objects.link(obj)
    bpy.ops.object.select_all(action='DESELECT')
    obj.select_set(True)
    bpy.ops.wm.stl_export(filepath=f"{folder}/{name}.stl", export_selected_objects=True, global_scale=1, forward_axis='Y', up_axis='Z')


given = json.load(open(f"{folder}/given.json"))
host, bust = load("host"), load("bust")
out = {"fit": [swap.similarity(np.array(given["from"]), np.array(given["to"]), s).tolist() for s in (True, False)]}
co, tris = core.keep_side(bust, Matrix(given["keep"]))
save(core.new_mesh("b_head", co, tris), "b_head")
for case in given["cases"]:
    mesh, report = core.swap(host, Matrix(), load("b_head"), Matrix(given["place"]), Matrix(given["plane"]),
                             neck=case["neck"], shape=case["shape"], voxel=case["cell"], transition=case["transition"])
    save(mesh, "b_" + case["name"])
    out[case["name"]] = report
json.dump(out, open(f"{folder}/blender.json", "w"))
