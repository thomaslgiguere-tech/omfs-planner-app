"""The mini OMFS Planner's own cutting on its own synthetic arches, for `cargo run -p plan --example parite_segments`.
Its code is only read.  Blender -b --factory-startup --python blender_segments.py -- <folder> <mini-omfs-planner>"""
import json, sys, tempfile
from pathlib import Path
sys.dont_write_bytecode = True
import bpy, numpy as np
folder, root = sys.argv[sys.argv.index("--") + 1:]
sys.path[:0] = [f"{root}/extension", f"{root}/tests"]
import mini_omfs_planner as mini, synthetic
from mini_omfs_planner import export, model, objects, segments
mini.register()
W = synthetic.WIDTH
SETS = {"three": [-2 * W, 2 * W], "one_side": [3 * W], "four": [-3 * W, 0, 3 * W], "centrals": [0], "five": [-4 * W, -2 * W, 2 * W, 4 * W]}
FREE = [[2.5, 8.0, 0.0, 0.0], [2.5, 8.0, 1.1, -0.6], [-1.3, 8.0, -2.0, 3.0]]
out = {}
scene = bpy.context.scene
for palate in (False, True):
    for obj in list(bpy.data.objects):
        bpy.data.objects.remove(obj)
    segments._state.clear()
    name = "palate" if palate else "horseshoe"
    co, tris = synthetic.scan(palate)
    path = Path(folder) / f"{name}_scan.stl"
    export.write_stl(path, co[tris])
    bpy.ops.mini_omfs.import_scans(filepath=str(path))
    scan = objects.current_scan(scene)
    scan.mini_omfs.arch = 'UPPER'
    bpy.ops.mini_omfs.make_model()
    part = objects.model_of(scene, scan)
    st = segments.state(scene, scan)
    arch = st['arch']
    export.write_stl(Path(folder) / f"{name}_model.stl", segments.world_points(part)[model.triangles(part.data)])
    here = out[name] = {"up": arch['frame'][3].tolist(), "anterior": arch['frame'][1].tolist(), "mid": arch['mid_s'], "stop": arch['stop'],
                        "contacts": [segments.to_3d(arch, c['point']).tolist() for c in st['cuts']], "free": [], "sets": {}}
    for t, h, dx, dy in FREE:
        at = synthetic.on_arch(t * W)
        p = np.array((at[0] + dx, at[1] + dy, h))
        q = segments.to_2d(arch, p[None])[0]
        cut = segments.make_cut(arch, segments.free_position(scan, arch, q), True)
        here["free"].append({"at": p.tolist(), "point": segments.to_3d(arch, cut['point']).tolist()})
    for key, wanted in SETS.items():
        scan.mini_omfs.cuts.clear()
        for t in wanted:
            st = segments.state(scene, scan)
            segments.toggle(scan, min(st['cuts'], key=lambda c: abs(c['s'] - arch['mid_s'] - t)))
        made, error = segments.split(scene, scan)
        assert not error, error
        l = here["sets"][key] = {"wanted": wanted, "parts": []}
        for k, obj in enumerate(made):
            r = export.solid_check(export.corners(obj))
            p = segments.world_points(obj)
            export.write_stl(Path(folder) / f"{name}_{key}_{k + 1}.stl", export.corners(obj))
            l["parts"].append({"volume": r["volume"], "closed": bool(r["closed"]), "pieces": int(r["pieces"]), "low": p.min(0).tolist(), "high": p.max(0).tolist()})
        segments.unsplit(scene, scan)
json.dump(out, open(f"{folder}/blender.json", "w"))
print("WRITTEN")
