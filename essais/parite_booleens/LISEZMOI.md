# Essai : booléens de Blender contre bibliothèque Manifold seule (2026-12-28)

Maillages synthétiques seulement (sphère bosselée, cylindre, boîte). Depuis ce dossier :

```sh
/Applications/Blender.app/Contents/MacOS/Blender -b --factory-startup --python blender_reference.py -- "$PWD/in.npz"
uv venv --python 3.13 .venv && uv pip install --python .venv/bin/python manifold3d==4.0.0 trimesh rtree scipy
.venv/bin/python comparer.py
```

Résultats et conclusions : `docs/plan.md`, section 4.

## Le même essai depuis Rust (`rust/`)

Demande Rust et cmake. Depuis `rust/`, avec le `in.npz` et le `.venv` créés plus haut :

```sh
../.venv/bin/python preparer.py ../in.npz && cargo run --release && ../.venv/bin/python verifier.py ../in.npz
```

## Maillage ouvert : fermer une copie, puis couper

Avec le `in.npz` et le `.venv` du premier essai : `.venv/bin/python fermer.py`. Résultat et limites :
`docs/construction.md`, section 4.
