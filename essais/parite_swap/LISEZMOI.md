# Essai : « Remplacer une partie » contre l'add-on Object Creator Modificator (2026-12-30)

**Question** : avec les mêmes objets, la même ligne et les mêmes points, l'application donne-t-elle le même objet que
« Swap d'objets » de l'add-on (version 0.3.1) ?

Le code de l'add-on n'est pas recopié : il tourne, seulement lu, dans un Blender 5.2.2 sans fenêtre. Formes synthétiques
(un bloc à deux piliers, une tête bosselée sur un cou et un socle).

## Critères, écrits avant de mesurer

| Mesure | Tolérance |
|---|---|
| Alignement par points (déplacement, rotation, taille) | 0,000 1 mm sur chaque point |
| Triangles remplacés, triangles gardés | les mêmes nombres |
| Triangles gardés | identiques au bit près, des deux côtés |
| Partie du donneur gardée par une ligne (volume, encombrement) | 0,01 % ; 0,001 mm |
| Bords ouverts au raccord | 0 |
| Surface de la nouvelle partie, dans les deux sens | 1 finesse (la grille ne tombe pas au même endroit) |
| Volume total | 0,1 % |

## Résultat (2026-12-30)

| Mesure | Ici / add-on |
|---|---|
| Alignement, avec et sans la taille | écart de 0,000 000 000 000 01 mm |
| Partie du donneur gardée | 3532,7964 / 3532,7964 mm³, fermée des deux côtés |
| Triangles gardés ; remplacés | 4312 / 4312, identiques au bit près ; 1268 / 1268 |
| Bords ouverts au raccord | 0 / 0 |
| Volume total (trois réglages) | écart de 0,01 %, 0,001 % et 0,03 % |
| Au-dessus du raccord : la nouvelle partie | au pire 0,005 mm |
| Surface, 95 % (finesse 0,10 ; 0,10 ; 0,15) | 0,023 ; 0,020 ; 0,072 mm |
| Surface, au pire | **0,18** ; 0,10 ; 0,14 mm |

**Tout est dans les tolérances sauf un point :** avec les réglages de départ, le creux adouci du raccord s'écarte de 0,18 mm
au pire, pour 0,10 demandé. C'est la surface inventée entre les deux objets : elle dépend du découpage en triangles, qui
n'est pas le même dans les deux moteurs. Le nombre de passes est ajusté à la grandeur des triangles pour lisser autant ;
la tolérance n'a pas été changée après coup.

Refaire : `cargo run --release -p kernel --example parite_swap write <dossier>`, puis `blender_swap.py`, puis `compare`.
