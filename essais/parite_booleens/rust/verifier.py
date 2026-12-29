import numpy as np, trimesh, sys, os
d = np.load(sys.argv[1])
for n in ('vis', 'coupe', 'union', 'coplanaire', 'gros'):
    if not os.path.exists(f'{n}_Rv.bin'): print(n, 'no result'); continue
    M = trimesh.Trimesh(d[f'{n}_MANIFOLDv'], d[f'{n}_MANIFOLDt'], process=False)
    R = trimesh.Trimesh(np.fromfile(f'{n}_Rv.bin').reshape(-1, 3), np.fromfile(f'{n}_Rt.bin', '<u8').reshape(-1, 3).astype(int), process=False)
    e = max(trimesh.proximity.closest_point(R, M.vertices[::50 if n == 'gros' else 1])[1].max(), trimesh.proximity.closest_point(M, R.vertices[::50 if n == 'gros' else 1])[1].max())
    print(f'{n}: triangles {len(R.faces)} / Blender {len(M.faces)}, volume {R.volume:.4f} / {M.volume:.4f}, closed {R.is_watertight}, surface gap {e:.2e} mm, Blender {float(d[n+"_MANIFOLDdt"]):.3f} s')
