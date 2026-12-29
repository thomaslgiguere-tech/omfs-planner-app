# Essai : le guide de l'application contre celui de l'add-on (2026-12-29)

**Question** : à partir du même os, de la même zone peinte et des mêmes clics, l'application fabrique-t-elle le même guide
et la même chape que l'add-on ?

L'add-on n'est pas recopié ici : son propre code (`../omfs-planner`, seulement lu) tourne dans un Blender 5.2.2 sans fenêtre.

## Critères, écrits avant de mesurer

La comparaison se fait en deux temps, pour qu'un écart de la coque ne cache pas un écart des pièces.

**A. La coque** (zone peinte, puis extraite). Les deux moteurs ne découpent pas le bord de la zone de la même façon : on ne
demande pas une surface identique, mais le même guide pour la main.

| Mesure | Tolérance |
|---|---|
| Jeu entre l'intrados et l'os, loin du bord : écart entre les deux | 0,02 mm |
| Épaisseur médiane : écart entre les deux | 0,05 mm |
| Surfaces intérieure et extérieure, à plus de 2 mm du bord : écart (95 %) | 0,10 mm |
| Bord : écart | 1 longueur d'arête de l'os |

**B. Tout ce qui s'ajoute** (trait, manchons, trous, coupe plane, renfort, pins, bras, appui, Méga Boolean), en partant
**de la même coque** des deux côtés : celle de Blender.

| Mesure | Tolérance |
|---|---|
| Surface, dans les deux sens, au pire | 0,001 mm (règle de `CLAUDE.md`) |
| Volume | 0,01 % |
| Pièce fermée, nombre de morceaux | identiques |

## Résultat (2026-12-29)

**Le guide a les mêmes chiffres que celui de l'add-on.** Essayé sur un menton synthétique et sur la mandibule du cas d'essai
(lue seulement ; rien du cas n'est gardé ici).

### A. La coque

| Mesure | Menton synthétique (ici / Blender) | Vraie mandibule (ici / Blender) |
|---|---|---|
| Jeu avec l'os, médiane | 0,100 / 0,100 mm | 0,100 / 0,100 mm |
| Épaisseur, médiane | 2,967 / 2,986 mm | 3,001 / 2,999 mm |
| Surfaces à plus de 2 mm du bord (95 %) | 0,088 mm | 0,015 mm |
| Bord (95 %) ; arête moyenne de l'os | 0,40 mm ; 0,78 mm | 0,16 mm ; 0,28 mm |
| Triangles qui se croisent | 0 / 0 | 18 / 224 |

Dans les tolérances, **après une correction**. Avant elle, le guide dépassait celui de Blender de 0,44 mm tout autour sur la
vraie mandibule (1,25 mm sur le menton synthétique). Il s'arrête maintenant juste à l'intérieur de ce qui est peint, comme là-bas.

### B. Tout ce qui s'ajoute, à partir de la même coque

Neuf pièces par os : trait au-dessus et en dessous, manchons, trous de fixation et d'irrigation, coupe plane, renfort, pins
(dont une avec un pont), puis le guide complet et sa chape (mâles, bras, appuis osseux, renforts entre bras).

| Mesure | Résultat |
|---|---|
| Volume | 0,00002 % d'écart au pire : tenu |
| Fermé, nombre de morceaux | identiques, une fois les miettes de Blender mises de côté : tenu |
| Surface, 95 % des points | 0,00002 mm : tenu |
| Surface, au pire | **pas tenu partout** : 0,01 mm au plus, sauf 0,03 mm en un endroit du guide à pins (et du guide complet) de la vraie mandibule |
| Triangles qui se croisent (hors critères) | guide à pins et guide complet : 7 / 0 sur le menton synthétique, 36 / 40 sur la vraie mandibule, venus surtout de la coque |

Le 0,001 mm n'est donc pas atteint en quelques points. Au plus 4 sommets par pièce, sur des milliers, le dépassent ; le reste
des écarts tombe entre des sommets identiques, là où les deux moteurs découpent autrement leurs triangles. C'est sans effet sur
le volume, et plus petit qu'un détail imprimable.

Un écart de 0,4 mm est mesuré sur le guide complet synthétique : c'est un repli sans épaisseur laissé par **Blender**, pas ici.

### Ce que la comparaison a fait changer dans l'application

- Le bord de la coque (ci-dessus).
- Les facettes des cylindres, pins, bras et renforts tombent aux mêmes endroits : l'écart passe de 0,002 à 0,00001 mm (95 %).
- Les miettes sans volume (moins de 0,001 mm³) laissées autour d'un renfort sont retirées. Sans cela, un renfort bien placé
  donnait 22 morceaux et la vérification refusait la pièce.
- Le pied de l'appui osseux est découpé comme dans l'add-on.

### Pas comparé

Sculpture d'un guide, texte, « Effacer et combler », « Refaire le maillage », guide qui suit le segment, pins entre modèles
dentaires, renfort de 8 mm (essayé à 5 mm), un deuxième patient. Une seule zone peinte par os, et rien d'imprimé.

### Refaire

Le test `crates/plan/tests/parite_guide.rs` garde les chiffres de Blender et repasse à chaque fois. Pour tout refaire, avec
`X=target/release/examples/parite_guide` et `D` un dossier hors du projet (un cas `.omfs` peut suivre `os $D`) :

```sh
cargo build --release -p plan --example parite_guide
$X os $D
TMPDIR=$D BLENDER_USER_RESOURCES=$D/blender /Applications/Blender.app/Contents/MacOS/Blender -b --factory-startup --python essais/parite_guide/blender_guide.py -- $D coque
$X clics $D
TMPDIR=$D BLENDER_USER_RESOURCES=$D/blender /Applications/Blender.app/Contents/MacOS/Blender -b --factory-startup --python essais/parite_guide/blender_guide.py -- $D pieces
$X compare $D
```

`TMPDIR` et `BLENDER_USER_RESOURCES` gardent intacts les réglages et la dernière session du Blender du chirurgien.
