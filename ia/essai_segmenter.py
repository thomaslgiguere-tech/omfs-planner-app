"""Checks of segmenter.py that need neither a scan nor the network: a made-up tooth whose true size is known.

    PYTHONPATH=<segmentation folder> <its python> ia/essai_segmenter.py
"""
import sys
import tempfile
from pathlib import Path

import numpy as np
import SimpleITK as sitk
from scipy import ndimage as nd

sys.path.insert(0, str(Path(__file__).resolve().parent))
import segmenter as s  # noqa: E402

STEP = np.array([.3, .3, .3])
SHAPE = (100, 80, 100)


def scene():
    """A tooth (ellipsoid 4 x 3 x 9 mm) standing in bone, its pulp, blurred like a scan. The network's answer is 0.4 mm too large."""
    x, y, z = (np.indices(SHAPE).T * STEP).T - np.array([15, 12, 15]).reshape(3, 1, 1, 1)
    r = np.sqrt((x / 4) ** 2 + (y / 3) ** 2 + (z / 9) ** 2)
    signed = nd.distance_transform_edt(r <= 1, sampling=STEP) - nd.distance_transform_edt(r > 1, sampling=STEP)   # mm to the surface
    bone = (z < -2) & (r > 1)
    pulp = np.sqrt((x / .8) ** 2 + (y / .8) ** 2 + (z / 5) ** 2) < 1
    gray = np.where(r <= 1, 2300., np.where(bone, 1300., 50.))
    gray[pulp] = 200
    gray = nd.gaussian_filter(gray, .35 / STEP).astype(np.float32)
    maps = np.zeros((5,) + SHAPE, np.float32)
    t = np.clip(.5 + (signed + .4) / .6, 0, 1)
    t[pulp] = .1
    maps[s.UPPER] = t
    maps[0] = np.where(bone, 1 - t, 0)
    return maps, gray, r, z, pulp


def main():
    maps, gray, r, z, pulp = scene()
    new = s.snapped(maps, gray, STEP)[s.UPPER]
    crown = z > 1
    true = (r <= 1) & crown
    before, after = (abs(int(((m > .5) & crown).sum()) - int(true.sum())) / true.sum() for m in (maps[s.UPPER], new))
    print(f"couronne : volume faux de {100 * before:.1f} % avant, {100 * after:.1f} % après")
    assert before > .15 and after < .04
    assert (new[pulp] > .9).all(), "la pulpe reste ouverte"
    deep = z < -4                                            # in the bone the network keeps the say
    assert np.abs(new - maps[s.UPPER])[deep & ~pulp & (r > .9)].max() < .02
    print("racine dans l'os : inchangée ; pulpe : remplie")

    maps[s.UPPER][z > 4] = 0                                 # half a crown forgotten
    bone = np.full(SHAPE, 1300., np.float32)
    wide = np.pad(gray, ((0, 60), (0, 0), (0, 0)), constant_values=0)
    m = np.pad(maps, ((0, 0), (0, 60), (0, 0), (0, 0)))
    wide[-40:], m[0][-40:] = bone[:40], 1
    found = s.forgotten(m, wide, STEP, np.diag(STEP), np.zeros(3))
    print("émail oublié :", found)
    assert found and found[0][0] > 50
    m[s.UPPER][:100] = s.snapped(scene()[0], gray, STEP)[s.UPPER]
    assert s.forgotten(m, wide, STEP, np.diag(STEP), np.zeros(3)) == []

    # Lying slices: what comes back is on the grid of the scan, wherever the network looked.
    ref = sitk.GetImageFromArray(np.random.default_rng(0).random((20, 24, 28)).astype(np.float32))
    ref.SetSpacing((.4, .5, .6))
    ref.SetDirection((0, 0, -1, 1, 0, 0, 0, -1, 0))
    up = sitk.DICOMOrient(ref, "LPS")
    a = sitk.GetArrayFromImage(up)
    back = s.on_grid(np.stack([a] * 6), up, ref)
    assert np.abs(back[2] - sitk.GetArrayFromImage(ref).transpose(2, 1, 0)).max() < 1e-4
    print("coupes couchées : aller-retour exact")

    with tempfile.TemporaryDirectory() as folder:
        path = Path(folder) / "x_probabilites.nrrd"
        path.write_bytes(b"ancien")
        s.write(back, ref, path)
        s.write(back, ref, path)
        assert sorted(f.name for f in Path(folder).iterdir()) == ["x_probabilites.nrrd", "x_probabilites_avant.nrrd"]
        assert (Path(folder) / "x_probabilites_avant.nrrd").read_bytes() == b"ancien"
    print("ancien fichier : gardé, jamais écrasé")


if __name__ == "__main__":
    main()
