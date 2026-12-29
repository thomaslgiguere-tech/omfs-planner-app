"""The supports of the test piece, by the add-on's own code, against the application's.

    OMFS_SORTIE=/un/dossier cargo test -p services --release -- --ignored
    PYTHONDONTWRITEBYTECODE=1 Blender -b --factory-startup --python blender_impression.py -- /un/dossier /chemin/omfs-planner
"""
import importlib, json, sys, tempfile, types
from pathlib import Path
import numpy as np
import bpy  # noqa: F401  (print_chain meshes with Blender's own libraries)

out, addon = map(Path, sys.argv[sys.argv.index("--") + 1:][:2])
folder = addon / "extension" / "omfs_planner"
package = types.ModuleType("omfs_essai")
package.__path__ = [str(folder)]
sys.modules["omfs_essai"] = package
chain = importlib.import_module("omfs_essai.print_chain")


def stl(name):
    raw = np.frombuffer((out / f"{name}.stl").read_bytes()[84:], np.dtype([("n", "<f4", 3), ("v", "<f4", (3, 3)), ("a", "<u2")]))["v"].reshape(-1, 3)
    v, i = np.unique(raw, axis=0, return_inverse=True)
    return v.astype(float), i.reshape(-1, 3)


def volume(v, t):
    a, b, c = (v[t[:, k]] for k in range(3))
    return abs(np.einsum("ij,ij->i", a, np.cross(b, c)).sum() / 6)


profiles = folder / "print_profiles"
printer = json.loads((profiles / "printers" / "elegoo_mars_4_ultra.json").read_text())
resin = json.loads((profiles / "resins" / "elegoo_abs_like_v3_translucent.json").read_text())
supports = {"enable": True, "pad": False, "lift": 5.0, "density": 100, "tip": 0.4}
mine = dict(l.split(" = ", 1) for l in (out / "reglages.ini").read_text().splitlines())
theirs = {k: str(v) for k, v in chain.slicer_config(printer, resin, supports).items()}


def same(a, b):
    try:
        return float(a) == float(b)
    except (TypeError, ValueError):
        return a == b


print("REGLAGES", len(theirs), "differents :", {k: (mine.get(k), v) for k, v in theirs.items() if not same(mine.get(k), v)}, "en trop :", set(mine) - set(theirs))
v, t = stl("piece")
part = chain.Part("piece", v, t, [stl("bloqueur")], (0, 0))
with tempfile.TemporaryDirectory() as work:
    p = chain.support_preview(part, printer, resin, supports, chain.find_tool("PrusaSlicer"), work)
a, b = stl("supports"), (np.asarray(p.vertices, float), np.concatenate([np.asarray(p.triangles, int).reshape(-1, 3), np.asarray(p.quads, int)[:, [0, 1, 2]], np.asarray(p.quads, int)[:, [0, 2, 3]]]))
print("ADD-ON  volume %.2f boite %s %s soulevement %.3f resine %.3f couches %d" % (volume(*b), b[0].min(0).round(2), b[0].max(0).round(2), p.lift, p.resin_ml, p.layers))
print("APPLI   volume %.2f boite %s %s" % (volume(*a), a[0].min(0).round(2), a[0].max(0).round(2)))
