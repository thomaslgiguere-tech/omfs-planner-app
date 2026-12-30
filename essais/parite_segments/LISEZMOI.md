# Essai : couper un modèle imprimé en segments, contre le mini OMFS Planner (2026-12-30)

**Question** : avec le même scan et le même modèle fermé, l'application coupe-t-elle au même endroit que le mini OMFS
Planner pour DO (version 0.2.0) ?

Son code n'est pas recopié : il tourne, seulement lu, dans un Blender 5.2.2 sans fenêtre, sur ses propres arcades
synthétiques (avec et sans palais). Deux arcades, cinq choix de traits, 32 segments.

## Critères

| Mesure | Tolérance |
|---|---|
| Traits proposés | autant, et chacun à moins de 1,5 mm du vrai contact (la tolérance de ses propres essais) |
| Trait libre | au même point, à 0,25 mm près (le pas de lecture de l'arcade) |
| Segments | le même nombre, fermés, d'un seul morceau, sur la même base |
| Volume de chaque segment | 1 % |

Les deux premiers critères viennent de ses essais. Celui du volume a été fixé après une première mesure à 1,7 %, une
fois séparés l'écart de lecture et l'écart de coupe.

## Résultat

| Mesure | Ici | Mini OMFS Planner |
|---|---|---|
| Traits proposés | 13 et 12 | 13 et 12 |
| Pire distance au vrai contact | 0,61 et 0,88 mm | 0,68 et 0,94 mm |
| Direction de l'avant de l'arcade, écart avec la vraie | 0,00° | 0,97° et 0,84° |
| Trait libre | écart de 0,15 mm | |
| Volume d'un segment, coupé par les mêmes points | écart de 0,41 % au pire | |
| Segments ouverts ou en morceaux | 0 sur 32 | 0 sur 32 |

- Les surfaces se suivent à 0,3 mm près (0,5 mm sur une arête), sauf à un endroit.
- **Défaut trouvé dans la référence** : avec deux traits du même côté et un palais, le mini OMFS Planner peut laisser une
  lamelle sans épaisseur au milieu du palais, jusqu'à 13 mm de long. Deux coupes y passent exactement par le même plan.
  Ici, la deuxième dépasse de 0,01 mm : la lamelle n'existe pas. Ce projet-là n'a pas été modifié.

## Refaire

```
Blender -b --factory-startup --python blender_segments.py -- <dossier> <mini-omfs-planner>
cargo run --release -p plan --example parite_segments <dossier>
```
