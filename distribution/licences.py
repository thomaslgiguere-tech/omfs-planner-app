"""Notices of the free software inside the application: python licences.py [target, the Mac's by default] > LICENCES-TIERCES.txt"""
import collections, json, pathlib, subprocess, sys

target = sys.argv[1] if len(sys.argv) > 1 else "aarch64-apple-darwin"
root = pathlib.Path(__file__).resolve().parent.parent
meta = json.loads(subprocess.run(["cargo", "metadata", "--offline", "--format-version", "1", "--filter-platform", target,
                                  "--manifest-path", str(root / "Cargo.toml")], capture_output=True, check=True).stdout)
packages = {p["id"]: p for p in meta["packages"]}
nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
# What the application links to: no build tools, no test tools.
seen, todo = set(), [i for i, p in packages.items() if p["name"] == "app" and i in meta["workspace_members"]]
while todo:
    i = todo.pop()
    if i in seen: continue
    seen.add(i)
    todo += [d["pkg"] for d in nodes[i]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]
used = sorted((packages[i] for i in seen if i not in meta["workspace_members"]), key=lambda p: (p["name"], p["version"]))

texts = collections.defaultdict(list)
def notices(folder, name):
    for f in sorted(folder.iterdir()):
        if f.is_file() and f.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "COPYRIGHT", "NOTICE", "UNLICENSE", "AUTHORS")):
            texts[f.read_text("utf8", "replace").strip()].append(name)
print("Logiciels libres contenus dans OMFS Planner. OMFS Planner lui-même est sous GPL 3 ou ultérieure.\n")
for p in used:
    print(f"{p['name']} {p['version']} : {p['license'] or 'voir plus bas'} : {p['repository'] or ''}")
    folder = pathlib.Path(p["manifest_path"]).parent
    notices(folder, p["name"])
    for sub in folder.rglob("*"):
        if sub.is_dir() and any(k in sub.name.lower() for k in ("font", "licens")): notices(sub, p["name"])
    for f in folder.rglob("*"):   # the fonts' own licences
        if f.is_file() and p["name"] == "epaint_default_fonts" and f.suffix == ".txt": texts[f.read_text("utf8", "replace").strip()].append(p["name"])
# The C++ code fetched when Manifold is built.
for src in sorted((root / "target/release/build").glob("manifold3d-sys/*/out")) + sorted((root / "target/release/build").glob("manifold3d-sys-*/out")):
    for f in src.rglob("LICENSE*"):
        if f.is_file() and "wasm" not in f.parts and "node_modules" not in f.parts: texts[f.read_text("utf8", "replace").strip()].append(f"manifold : {f.parent.name}")
for text, names in texts.items(): print("\n" + "=" * 100 + "\n" + ", ".join(sorted(set(names))) + "\n" + "-" * 100 + "\n" + text)
print(len(used), "composants,", len(texts), "textes", file=sys.stderr)
