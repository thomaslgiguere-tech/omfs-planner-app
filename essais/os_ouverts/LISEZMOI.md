# Essai 1b : couper de vrais os segmentés sans le mode Exact de Blender (2026-12-28)

**Question** : Manifold seul, après une réparation légère, peut-il faire toutes nos coupes sur de vrais os, même mal fermés ?

Code jetable. Les vrais cas sont lus sur place ; rien n'en est copié dans le dépôt.

## Critères, écrits avant le code

| # | Critère | Seuil |
|---|---|---|
| 1 | Coupe de génioplastie sur une vraie mandibule, même prisme que l'add-on, contre Exact (Blender 5.2.2) | Surface à 0,001 mm, volume à 0,01 %, résultat fermé |
| 2 | Coupe horizontale d'un vrai maxillaire et d'une vraie base de crâne (ouverte), contre Exact | Même critère, sauf sur les bouchons |
| 3 | Vraie mandibule percée exprès : petits trous, trou de 5 mm, trou traversé par la coupe | Fermé ; à plus de 0,5 mm d'un bouchon, surface à 0,001 mm de la mandibule intacte coupée pareil ; bouchons comptés |
| 4 | Scan intra-oral (grand bord libre) | Refusé, avec la raison |
| 5 | 20 booléens de suite sur un guide synthétique | Fermé, une seule pièce, volume attendu à 0,01 % |
| 6 | Pièces qui se croisent dans un même maillage | Unies correctement, ou refusées clairement |
| 7 | Durée d'une coupe de mandibule, réparation comprise | Moins de 1 s |

## Résultat : les 7 critères sont atteints (Mac M5 Pro)

État des vrais maillages d'un cas : mandibule et maxillaire **fermés**, à part des triangles en double dans la mandibule ;
base du crâne avec 4 petits trous. Seuls les scans intra-oraux sont vraiment ouverts, sur tout leur bord.

| # | Mesure |
|---|---|
| 1 | Génioplastie droite et inclinée de 12° : écart d'au plus 0,00023 mm avec Exact, même volume, fermé |
| 2 | Maxillaire : 0,00058 mm, même volume. Base du crâne : 0,00006 mm hors bouchons, volume à 0,0008 % ; notre résultat est fermé, celui d'Exact garde 5 arêtes libres |
| 3 | 200 petits trous, trou de 5 mm au menton, trou de 5 mm traversé par la coupe : fermés, 0,00013 mm hors bouchons. Sous un bouchon de 5 mm, la surface s'écarte de 0,16 à 0,19 mm du vrai os |
| 4 | Scan intra-oral refusé : « trou de 285 mm de tour » |
| 5 | 20 booléens : fermé, une pièce, volume exact. Aussi 20 trous de vis de suite dans le vrai segment : 0,02 s chacun au pire |
| 6 | Pièces séparées qui se chevauchent : unies correctement. Pièce repliée sur elle-même : détectée |
| 7 | 0,24 s, réparation comprise (Exact : 1,7 à 3,5 s pour la coupe seule) |

**Limites** : un seul cas réel, coupes planes seulement (pas encore BSSO ni guide réel). Le seuil de 20 mm de tour au-delà duquel un
trou est refusé est un choix provisoire.

**À retenir pour l'application**
- La réparation (`src/repair.rs`) ne déplace aucun point : elle enlève les triangles en double et ajoute des bouchons.
- Un bouchon est plat : il faut le montrer, surtout s'il touche la zone d'appui d'un guide.
- Un os réel peut se croiser un peu (21 triangles au maxillaire) sans gêner la coupe : avertir, ne pas refuser.
- Le renfort de guide replié sur lui-même (`pins.py`) se construira en morceaux simples, unis ensuite.

## Lancer

Demande Rust, cmake et Blender 5.2.2. Le dossier temporaire contient la géométrie du cas : **hors du dépôt**, à effacer après.

```sh
cargo test --release
cargo run --release -- couper <dossier du cas> <dossier temporaire>
# pour chaque cas : genio, genio_12deg, maxillaire, base_crane
/Applications/Blender.app/Contents/MacOS/Blender -b --factory-startup --python blender_exact.py -- <dossier temporaire> <cas>
cargo run --release -- comparer <dossier temporaire>
```
