#!/usr/bin/env python3
"""Segmentation of a CBCT or CT for OMFS Planner: skull and maxilla, mandible, upper teeth, lower teeth, canals.

    python segmenter.py [--progres] --sortie FOLDER <DICOM folder | .dcm | .nrrd | .nii(.gz) | .mha>

Same network as before (DentalSegmentator, Dot et al. 2024, CC BY 4.0, nnU-Net), run by the add-on's segment.py, which
is imported and not modified. What changes is what it is given and what is done of its answer:
1. upright: nnU-Net ignores the direction of the slices and learned on axial ones. A series saved as sagittal or
   coronal slices is turned first (measured: 200 mm3 of enamel forgotten without it, 4 mm3 with it);
2. the whole head once, then the teeth alone, enlarged 1.2 times: neighbours are better separated;
3. the crowns' surface goes where the image itself is half way between the tooth and what is beside it. Near bone the
   network keeps the say;
4. closed cavities inside a tooth (the pulp) are filled;
5. a check that needs no reference: what is denser than any bone, near the teeth, and was given to no tooth, is said.
A file made by the earlier program is kept beside the new one, under another name.

Everything stays on this computer. The scan is only read. Output: <name>_probabilites.nrrd (0-255, grid of the scan).
"""
import argparse
import sys
import time
from pathlib import Path

import numpy as np
import SimpleITK as sitk
from scipy import ndimage as nd

import segment
from dicom_input import log, read_input

BONES, UPPER, LOWER = (0, 1), 2, 3
ZOOM = 1.2             # the teeth are shown to the network this much larger
MARGIN = 14.0          # mm around the teeth, for the second look
FEATHER = 5.0          # mm over which the second look replaces the first
BAND = 0.7             # mm on each side of the network's surface where the image may move it
NEAR = 1.0             # mm: radius over which the tooth's and its surroundings' own gray values are averaged
SOFT = 900.0           # HU: denser than this is never counted as surroundings
CONTRAST = 300.0       # HU: least difference between a tooth and its surroundings
HU = (-300.0, 3000.0)  # what the gray values are clipped to (air, metal)
ENAMEL_OVER = 1.03     # enamel = denser than 99.9 % of the bone away from the teeth, times this
ENAMEL_REACH = 6.0     # mm around the teeth where forgotten enamel is looked for
ENAMEL_SAID = 10.0     # mm3: smallest forgotten piece worth saying
FRONT = 10.0           # mm on each side of the middle of the teeth: said to be in front
MARK = "omfs_segmenter"  # in the header of the files made here (read by crates/services/src/ai.rs)
VERSION = "2"
segment.AFTER_TILES_S = 40    # s, about: what follows the first look, for the time left


def spacing(ref):
    return np.array(ref.GetSpacing())


def look(network, image, zoom=1.0):
    """The six probabilities (background first), z y x, on the grid of `image`."""
    a = sitk.GetArrayFromImage(image).astype(np.float32)[None]
    given = {"spacing": [s * zoom for s in image.GetSpacing()[::-1]]}
    return network.predict_single_npy_array(a, given, None, None, True)[1]


def on_grid(maps, image, ref):
    """The five structures on the grid of the scan, 0-1, index x y z."""
    out = np.empty((5,) + tuple(ref.GetSize()), np.float32)
    same = image.GetSize() == ref.GetSize() and np.allclose(image.GetDirection(), ref.GetDirection())
    for k in range(5):
        if same:
            out[k] = maps[k + 1].transpose(2, 1, 0)
            continue
        q = sitk.GetImageFromArray(maps[k + 1].astype(np.float32))
        q.CopyInformation(image)
        q = sitk.Resample(q, ref, sitk.Transform(), sitk.sitkLinear, 0.0)
        out[k] = sitk.GetArrayFromImage(q).transpose(2, 1, 0)
    return out


def box(mask, margin, sp):
    """Slices around a mask, with a margin in mm."""
    found = []
    for axis in range(3):
        line = np.flatnonzero(mask.any(axis=tuple(a for a in range(3) if a != axis)))
        m = int(np.ceil(margin / sp[axis]))
        found.append(slice(max(line[0] - m, 0), min(line[-1] + m + 1, mask.shape[axis])))
    return tuple(found)


def snapped(maps, gray, sp):
    """Teeth against air and soft tissue: the surface goes where the image is half way between the two."""
    gray = np.clip(gray, *HU)
    bone = np.maximum(maps[0], maps[1])
    out = maps.copy()

    def mean(a, r):
        return nd.gaussian_filter(a, r / sp, truncate=3)
    clear = ((maps[UPPER] + maps[LOWER] < .1) & (bone < .15) & (gray < SOFT)).astype(np.float32)
    beside = mean(clear, NEAR)
    outside = mean(gray * clear, NEAR) / np.maximum(beside, 1e-6)
    near_bone = mean((bone > .3).astype(np.float32), .6)
    for k in (UPPER, LOWER):
        t = maps[k]
        core = (t > .9).astype(np.float32)
        inner = mean(core, NEAR)
        inside = mean(gray * core, NEAR) / np.maximum(inner, 1e-6)
        m = t > .5
        far = np.where(m, nd.distance_transform_edt(m, sampling=sp), nd.distance_transform_edt(~m, sampling=sp))
        image = np.clip(.5 + (gray - (inside + outside) / 2) / np.maximum(inside - outside, CONTRAST), 0, 1)
        w = np.clip((BAND - far) / .3, 0, 1) * np.clip(1 - near_bone / .25, 0, 1)
        w *= np.clip(beside / .02, 0, 1) * np.clip(inner / .02, 0, 1) * np.clip(1 - maps[UPPER + LOWER - k] / .3, 0, 1)
        t = ((1 - w) * t + w * image).astype(np.float32)
        solid = nd.binary_fill_holes(t > .3)                 # .3: closed at any threshold the surgeon may choose above it
        inside_only = solid & (nd.distance_transform_edt(solid, sampling=sp) > BAND) & (t <= .95) & ~(bone > .5)
        t[inside_only] = 1.0
        out[k] = t
    return out


def forgotten(maps, gray, sp, to_mm, origin):
    """Enamel given to no tooth: [(mm3, where)], the largest first. None when the scan's gray values do not allow it."""
    teeth = np.maximum(maps[UPPER], maps[LOWER])
    away = nd.distance_transform_edt(teeth < .25, sampling=sp)
    bone = gray[(np.maximum(maps[0], maps[1]) > .94) & (away > 4)]
    if bone.size < 10000:
        return None
    level = float(np.percentile(bone, 99.9)) * ENAMEL_OVER
    if np.percentile(gray[teeth > .94], 90) < level:         # teeth no denser than bone: nothing can be said
        return None
    pieces, n = nd.label((gray > level) & (teeth < .4) & (away < ENAMEL_REACH))
    sizes = np.bincount(pieces.ravel())[1:] * float(np.prod(sp)) if n else np.zeros(0)
    middle = [(to_mm @ np.argwhere(maps[k] > .5).mean(0) + origin) if (maps[k] > .5).any() else None for k in (UPPER, LOWER)]
    around = np.mean([m for m in middle if m is not None], axis=0)
    out = []
    for i in np.argsort(-sizes):
        if sizes[i] < ENAMEL_SAID:
            break
        at = to_mm @ np.array(nd.center_of_mass(pieces == i + 1)) + origin
        up = middle[1] is None or (middle[0] is not None and at[2] > around[2])
        side = "devant" if abs(at[0] - around[0]) < FRONT else "à gauche" if at[0] > around[0] else "à droite"
        out.append((float(sizes[i]), f"{side}, en {'haut' if up else 'bas'}"))
    return out


def blend(maps, better, sp):
    """The second look over the first, fading out toward the border of its box."""
    size = better.shape[1:]
    w = np.ones(size, np.float32)
    for axis in range(3):
        i = np.arange(size[axis])
        ramp = np.clip(np.minimum(i, i[::-1]) * sp[axis] / FEATHER, 0, 1).astype(np.float32)
        w *= ramp.reshape([-1 if a == axis else 1 for a in range(3)])
    return maps * (1 - w) + better * w


def segmented(ref, progress=lambda name: None):
    """(5 maps 0-1 index x y z, forgotten enamel in mm3 or None) of a scan."""
    network = segment.make_fast_predictor(0.5, False, True, 1)
    upright = sitk.DICOMOrient(ref, "LPS")
    if upright.GetDirection() != ref.GetDirection():
        log("Coupes remises à l'endroit avant l'IA")
    sp = spacing(ref)
    log("Tête entière : premier passage")
    maps = on_grid(look(network, upright), upright, ref)
    teeth = np.maximum(maps[UPPER], maps[LOWER]) > .5
    if teeth.sum() * np.prod(sp) < 200:
        log("Aucune dent trouvée")
        return maps, None
    log("Dents : second passage, agrandi")
    b = box(teeth, MARGIN, sp)
    part = ref[b[0], b[1], b[2]]
    up = sitk.DICOMOrient(part, "LPS")
    near = blend(maps[(slice(None),) + b], on_grid(look(network, up, ZOOM), up, part), sp)
    progress("ecriture")
    log("Dents : contours calés sur l'image")
    gray = sitk.GetArrayFromImage(part).transpose(2, 1, 0).astype(np.float32)
    near = snapped(near, gray, sp)
    maps[(slice(None),) + b] = near
    to_mm = np.array(ref.GetDirection()).reshape(3, 3) * sp
    return maps, forgotten(near, gray, sp, to_mm, np.array(part.GetOrigin()))


def keep_earlier(path):
    """A file of the earlier program is never overwritten: it takes another name."""
    if not path.exists():
        return
    with open(path, "rb") as f:
        if MARK.encode() in f.read(4096):
            return
    n = 1
    while (other := path.with_name(path.name.replace("_probabilites", f"_probabilites_avant{n if n > 1 else ''}"))).exists():
        n += 1
    path.rename(other)
    log(f"Ancienne segmentation gardée : {other.name}")


def write(maps, ref, path):
    import nrrd
    sp, direction = spacing(ref), np.array(ref.GetDirection()).reshape(3, 3)
    header = {
        "type": "uint8", "dimension": 4, "space": "left-posterior-superior",
        "space directions": np.vstack(([np.nan] * 3, (direction * sp).T)), "space origin": np.array(ref.GetOrigin()),
        "kinds": ["list", "domain", "domain", "domain"], "encoding": "gzip", "labels": ['"structure"', '""', '""', '""'],
        MARK: VERSION,
    }
    for value, name, _ in segment.SEGMENTS:
        header[f"structure_{value - 1}"] = name
    data = np.clip(np.rint(maps * 255), 0, 255).astype(np.uint8)
    unfinished = path.with_name(path.name + ".partiel.nrrd")
    nrrd.write(str(unfinished), data, header, compression_level=4)
    keep_earlier(path)
    unfinished.replace(path)                                 # never a half-written file under the final name


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("scan", type=Path)
    parser.add_argument("--sortie", type=Path, default=None)
    parser.add_argument("--serie", default=None)
    parser.add_argument("--progres", action="store_true")
    args = parser.parse_args()
    start = time.time()
    segment.PROGRESS.on = args.progres
    segment.PROGRESS.start = start
    segment.PROGRESS.step("lecture")
    ref, base, folder = read_input(args.scan.expanduser().resolve(), args.serie)
    segment.PROGRESS.step("preparation")
    maps, enamel = segmented(ref, segment.PROGRESS.step)
    path = (args.sortie or folder) / f"{base}_probabilites.nrrd"
    write(maps, ref, path)
    segment.PROGRESS.step("termine", remaining=0, sortie=str(path))
    done = f"Segmentation terminée en {int(time.time() - start)} s"
    if enamel:
        done += " ; à vérifier, émail oublié : " + " ; ".join(f"{where} ({size:.0f} mm³)" for size, where in enamel[:4])
    log(done)


if __name__ == "__main__":
    try:
        main()
    except Exception as e:
        log(f"ERREUR : {e}")
        sys.exit(1)
