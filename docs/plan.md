# Plan de création du logiciel

Version 3, 2026-12-29 : étape 1 réussie, étapes 2 à 7 construites et à essayer (`journal.md`). Avec les réponses du chirurgien (section 12). Les choix marqués *(proposé)* ne sont pas décidés.

## 1. Le but

Ouvrir une application, choisir un cas, planifier, imprimer. Aucun menu qui ne serve pas à la chirurgie.

Réussi quand une génioplastie complète, du CBCT au guide exporté, se fait sans ouvrir Blender, avec le même résultat
que l'outil actuel ; puis de même pour un cas bimaxillaire.

**Hors du but** : animation, rendu, matériaux, éditeur de nodes, modélisation générale.

## 2. D'où on part

L'add-on, mesuré le 2026-12-28 : environ 30 000 lignes de Python, 181 commandes, 25 panneaux, 25 outils interactifs à
la souris, 107 tests. Ce que Blender lui fournit et qu'il faudra remplacer :

| Blender fournit | Utilisé pour | Difficulté |
|---|---|---|
| Fenêtre, panneaux, boutons | Toute l'interface | Moyenne |
| Vue 3D, navigation, sélection, poignées | Tout | Moyenne |
| Booléens | Ostéotomies, guides, trous, texte, pins | Faible en Manifold, **élevée** en Exact |
| Mode Sculpture | Zones, masque, lissage, Inflate | **Élevée** |
| Mode Édition (sélection de faces) | Atelier : sélectionner, effacer, combler | Moyenne à élevée |
| Modificateurs (épaisseur, lissage, remesh) | Coques, dégagement | Moyenne |
| Rayons et point le plus proche | Clics sur l'os, distances, assise des arcades | Faible |
| OpenVDB (grilles) | Segmentation, dents + os, impression | Moyenne |
| Annulation, fichier de cas | Tout | Moyenne, **à prévoir dès le départ** |
| Texte en relief | Étiquettes gravées | Faible |

Ce qui se garde tel quel : la segmentation et les repères IA (déjà hors de Blender), PrusaSlicer et UVtools. Ce qui se
réécrit avec l'add-on comme corrigé : les calculs numpy (assise de l'occlusion, recalage, céphalométrie, coupes du CBCT).

## 3. Le choix : une application neuve en Rust (décidé le 2026-12-28)

Critère du chirurgien : code léger, exécution très rapide, universel, dans l'esprit des applications « …Craft ».

| Chemin | Pour | Contre |
|---|---|---|
| **Rust** : fenêtre egui, 3D wgpu, booléens Manifold | Un seul programme compilé, rapide, même code sur Mac et Windows ; idéal pour la sculpture | Tous les calculs de l'add-on à réécrire |
| Python : Qt, VTK, Manifold (recommandé en version 1) | Reprend nos calculs tels quels | Plus lourd à livrer, plus lent dès qu'on sort des bibliothèques |
| Blender caché derrière notre fenêtre | Tous les outils déjà là | Reste un Blender déguisé, lourd |
| Application dérivée de 3D Slicer | CBCT et coupes déjà faits | On hérite de son interface |

**Le prix à payer** : les calculs numpy de l'add-on ne se copient pas, ils se réécrivent. L'add-on sert de corrigé : mêmes
entrées, mêmes chiffres. **Ce qui renverserait le choix** : l'échec de l'essai 1a ou 1c (section 10). On reviendrait
alors à Python.

### Ce qu'on prend des applications Craft

PdfCraft, installé sur ce Mac, dessine avec wgpu (vu dans son programme). Son code est libre (MIT ou Apache 2.0).
- **À imiter** : un noyau commun, utilisé par la fenêtre et par une version en ligne de commande. La nôtre servira aux
  tests automatiques et aux longs calculs.
- **À ne pas imiter** : le poids. PdfCraft pèse 464 Mo. Rust rend rapide, pas automatiquement petit.

### Composants

Existence, version et licence vérifiées sur crates.io le 2026-12-28. Seul Manifold a été essayé.

| Composant | Rôle | Licence |
|---|---|---|
| egui / eframe 0.38 | Fenêtre, panneaux | MIT ou Apache 2.0 |
| wgpu (la version exigée par egui) | Vue 3D : Metal sur Mac, DirectX ou Vulkan sur Windows | MIT ou Apache 2.0 |
| manifold3d 0.5 (bibliothèque Manifold 4.0.0) | Booléens | Apache 2.0 |
| parry3d 0.31 | Rayons, point le plus proche | Apache 2.0 |
| rayon 1.12 | Calculs répartis sur tous les cœurs | MIT ou Apache 2.0 |
| glam 0.33, bytemuck 1.25 | Vecteurs ; envoi des surfaces à la carte graphique | MIT ou Apache 2.0 ; aussi Zlib pour bytemuck |
| flate2 1.2, crc32fast 1 | Compression du fichier de cas et des images | MIT ou Apache 2.0 |
| png 0.18 | Captures, fichiers d'impression | MIT ou Apache 2.0 |
| skrifa 0.49, epaint_default_fonts 0.38 | Contours des lettres gravées ; police de l'application | MIT ou Apache 2.0 ; polices : OFL 1.1 et licence Ubuntu |
| pollster 1.0, winit 0.30 | Attente de la carte graphique ; Cmd+Q sur Mac (déjà dans egui) | Apache 2.0 ou MIT ; Apache 2.0 |

La lecture du CBCT, de JSON et du zip est écrite par nous : `dicom`, `serde` et `zip` n'ont pas été nécessaires.

- **IA** : elle reste en Python, dans un programme séparé, comme maintenant. La passer en Rust (ONNX) se regardera plus tard.
- **Grilles de distance** : Blender utilise OpenVDB. Rien d'équivalent et d'éprouvé trouvé en Rust ; à écrire nous-mêmes
  pour nos quelques usages, ou lier la bibliothèque C++. À décider à l'étape 4.

## 4. Les booléens : premier essai fait

Question : peut-on avoir les booléens de Blender sans Blender ? Le solveur « Manifold » de Blender est une bibliothèque
libre séparée. Elle a été comparée à Blender 5.2.2 sur des formes synthétiques (`essais/parite_booleens/`) :

| Cas | Écart de surface maximal | Volume |
|---|---|---|
| Trou de vis (soustraction) | 0,0000014 mm | identique |
| Coupe par une boîte | 0,0000043 mm | identique |
| Union | 0,0000042 mm | identique |
| Deux cubes collés face à face | 0 | identique |
| Maillage ouvert (un triangle manquant) | refusé par la bibliothèque | voir plus bas |

Sur une forme de 1,3 million de triangles, 0,19 s contre 0,28 s dans Blender ; le volume concorde, la surface n'a pas
été comparée. Le nombre de triangles diffère légèrement partout : la bibliothèque seule en fusionne quelques-uns.

**Le même essai depuis Rust** (2026-12-28) : écart de surface maximal de 0,0000013 mm, mêmes volumes, résultats fermés.
Sur 1,3 million de triangles : 0,19 s, lecture du fichier comprise, et écart de 0,0000009 mm sur un point vérifié sur 50.
Le programme d'essai pèse 2,6 Mo et ne demande rien d'autre sur le Mac.

**Conclusion** : pour les maillages fermés, le résultat est le même en pratique, et Rust ne change rien à ça.

**Reste à régler** : les maillages ouverts. Dans l'essai, le mode Manifold de Blender n'a rien coupé, avec un simple
avertissement ; son mode Exact a coupé. L'outil actuel se sert d'Exact pour l'ostéotomie de génioplastie et comme repli
ailleurs. Or Exact fait partie du code de Blender. Trois options, à départager par un essai :
1. fermer proprement une copie du maillage, puis Manifold *(proposé)* ;
2. extraire le solveur Exact du code de Blender, permis puisque le projet est en GPL ;
3. appeler Blender en arrière-plan pour ces cas seulement.

Pas encore testé : de vrais os segmentés, et une longue suite de booléens comme sur un guide complet.

## 5. Navigation

Principe : la main ne réapprend rien. On garde les gestes d'aujourd'hui et ceux de Blender, sans les exceptions.

| Geste | Effet |
|---|---|
| Glisser dans le vide ou avec l'outil Naviguer | Tourner |
| Shift + glisser | Déplacer la vue |
| Ctrl + bouton du milieu, molette, pincer | Zoom |
| Bouton du milieu ; Shift + bouton du milieu | Tourner ; déplacer la vue |
| Deux doigts ; Shift + deux doigts | Tourner ; déplacer la vue |
| C | Centrer sur le point sous la souris |
| 1, 3, 7 (Ctrl : côté opposé) ; 5 | Vues face, profil, dessus ; perspective ou orthographique |
| Clic ; Shift + clic | Sélectionner ; ajouter à la sélection |
| G, R, puis X, Y, Z | Déplacer, tourner, sur un axe |
| Pendant un déplacement : Shift ; Ctrl | Précis ; par crans |
| En sculpture : Shift ; Ctrl ; F ; Shift + F | Lisser ; inverser le pinceau ; taille ; intensité |
| W | Montrer ou cacher le maillage (arêtes, sommets) |

Règle : **la navigation marche toujours**, même au milieu d'un outil. Glisser sur un
segment tourne aussi la vue ; seules les poignées (ou G et R) le déplacent. Geste non prévu ici : faire comme Blender.

## 6. Coordonnées

Quatre systèmes, et pas plus :
1. **Patient** (LPS, mm) : celui du CBCT, où tout est enregistré.
2. **Clinique** : Francfort et plan médian, construit sur les repères ; tous les chiffres affichés y sont donnés en mots
   (avancement, impaction, gauche), jamais en X, Y, Z.
3. **Local** : le plan d'une ostéotomie ou l'axe d'une vis.
4. **Écran** : pour les clics.

## 7. Nodes et modificateurs

Pas d'éditeur de nodes. L'add-on ne s'en sert qu'en coulisse : carte de distance, tissus mous, surfaces de
segmentation. Ils deviennent des calculs ordinaires.

L'idée utile derrière, un résultat qui se recalcule quand on change une étape, est gardée sous forme de **recette** :
une liste lisible (« Coque 3 mm, 4 trous, texte ») où l'on modifie une valeur ou retire une étape.

## 8. L'écran *(proposé)*

- À gauche, les étapes du cas, cochées à mesure. Au centre, la 3D. À droite, les réglages de l'étape en cours seulement.
- Un panneau d'objets par rôle (os, dents, segments, guides) : œil, cadenas, transparence.
- En bas, ce que font les clics de l'outil actif.
- Pas de « modes » visibles : choisir un pinceau suffit, l'application gère le reste.

## 9. Architecture

```
interface        fenêtre, panneaux, outils à la souris
   |
commandes        chaque action, annulable
   |
plan du cas      objets, rôles, repères, segments, recettes ; fichier de cas
   |
noyau            booléens, coques, rayons, distances, recalage, occlusion
   |
services         DICOM, IA, tranchage et .goo (processus séparés)
```

**Serveur MCP local**, dès l'étape 2, désactivé par défaut (demandé par le chirurgien le 2026-12-28) : un agent IA peut capturer
la vue, lire l'état du cas et lancer les mêmes commandes annulables que l'interface. Il se branche sur la couche
« commandes », jamais sur le noyau. Détails : `construction.md`, morceau 2.8.

**Fichier de cas** : un seul fichier contenant le plan lisible, les maillages et un numéro de version, enregistré
automatiquement. Les cas `.blend` ne s'ouvriront pas directement : un bouton d'export dans l'add-on fera le pont. Il
servira aussi à comparer les deux outils sur le même cas.

## 10. Étapes

Chaque étape finit par un essai du chirurgien. On ne passe à la suivante que si le critère est atteint.

| # | Étape | Critère de réussite |
|---|---|---|
| 0 | Réviser ce plan et le registre | Fait le 2026-12-28 : décisions de la section 12 prises |
| 1 | **Quatre essais** : (a) fenêtre et navigation ; (b) booléens sur os réels et ouverts ; (c) sculpture ; (d) application double-cliquable | (a) fluide avec 1,5 M de triangles, gestes naturels ; (b) écart sous 0,001 mm ; (c) pinceau sans retard perceptible ; (d) s'ouvre sur un Mac et sur la machine virtuelle Windows sans rien installer d'autre |
| 2 | **Socle** : fenêtre, objets et rôles, cadenas, annulation, fichier de cas, import et export STL, vues cliniques, mesure, serveur MCP local (désactivé par défaut) | Ouvrir un cas, le regarder, mesurer, fermer, retrouver |
| 3 | **Génioplastie, planification** : recalage, repère, ostéotomie, mouvement, vis | Mêmes chiffres que l'add-on sur le même cas |
| 4 | **Atelier de guides** : coque, trous, manchons, pins, texte, retouche, sculpture | Un guide complet, imprimé et essayé |
| 5 | **CBCT** : DICOM, coupes, segmentation et repères IA | Du CBCT au plan sans autre logiciel |
| 6 | **Orthognathique** : Le Fort, BSSO, occlusion, splints, céphalométrie | Un cas bimaxillaire complet |
| 7 | **Impression** : plateau, supports, .goo | Une impression réussie |
| 8 | **Distribution** : installateurs, mises à jour, aide | Un collègue l'installe seul |

L'étape 1 passe avant tout le reste : elle dit si Rust tient. Pas de calendrier avant ses résultats.

## 11. Risques

| Risque | Réponse |
|---|---|
| Sculpture trop lente ou décevante | Essai 1c tôt ; seulement les pinceaux utilisés ; plan B : retour au chemin Python |
| Résultat géométrique différent sans qu'on le voie | Suite de parité automatique contre Blender 5.2.2 |
| Réécriture des calculs plus longue que prévu | Une étape à la fois ; l'add-on reste l'outil clinique entre-temps |
| Deux outils à maintenir | L'add-on reçoit surtout des corrections ; toute nouveauté clinique est aussi inscrite au registre |
| Vouloir tout refaire | Le registre et la règle « Simplifié par défaut » |
| Affichage du maillage absent sous Windows | Réglé le 2026-12-30 sans le compilateur DXC : l'application calcule elle-même la place dans le triangle (`pulled.wgsl`) ; absent seulement avec OpenGL |
| Windows découvert trop tard | Essai 1d sur la machine virtuelle. Sa carte graphique est simulée : la vitesse 3D devra être jugée sur un vrai PC ; l'installation IA actuelle est faite pour Apple Silicon seulement, à refaire |
| Mac et Windows bloquent les applications inconnues | Signature par compte développeur (payant), à prévoir à l'étape 8 |

### Licences

- **Décidé : libre, en GPL 3 ou ultérieure**, comme l'add-on. On peut donc reprendre du code de Blender, et du code MIT ou
  Apache 2.0 (dont celui des Craft), en citant la source.
- PrusaSlicer et UVtools sont en AGPL : les garder comme programmes séparés.
- DentalSegmentator (poids) : CC BY 4.0, à citer. ALI-CBCT et AMASSS ne sont plus
  utilisés (2026-12-29).

### Réglementation

Santé Canada cite la planification d'une chirurgie orthopédique ou dentaire parmi ses
[exemples de logiciels de classe II](https://www.canada.ca/fr/sante-canada/services/medicaments-produits-sante/instruments-medicaux/information-demandes/lignes-directrices/logiciels-titre-instruments-medicaux-ligne-directrice-document/exemples.html).
Une application distribuée ressemble plus à un produit qu'un add-on. À clarifier avec quelqu'un de compétent **avant**
de la distribuer pour un usage clinique. Rien ici n'est un avis juridique.

## 12. Décisions prises (2026-12-28)

| # | Question | Réponse du chirurgien |
|---|---|---|
| 1 | Licence | Libre (GPL) |
| 2 | Langage | Le plus rapide et le plus universel, dans l'esprit des Craft : donc Rust, sous réserve de l'étape 1 |
| 3 | Windows | Quand on veut ; il a une machine virtuelle |
| 4 | Première chirurgie complète | Génioplastie, comme pour l'add-on |
| 5 | Glisser sur un segment | Tourne la vue. Dans le doute, faire comme dans Blender |

## 13. Modules et mises à jour

Demandé par le chirurgien le 2026-12-28 : un cœur simple et des modules, comme les add-ons de Blender.

**Modules** *(construit)* : ils sont tous dans la même application et se cochent dans « Modules ». Décocher un module cache ses
panneaux, sans toucher au cas. De vrais add-ons séparés, écrits par d'autres, sont possibles plus tard, mais ils demandent une
interface stable et une façon de vérifier leur origine. Module envisagé : Implants.

**Actualiser** *(construit le 2026-12-29, à la demande du chirurgien)* : pendant qu'on modifie l'application, passer à la nouvelle version sans la fermer soi-même,
sans rouvrir le cas et sans perdre sa place. Réussi si :
- le cas, les changements non enregistrés, Cmd+Z, la caméra, les coupes, l'objet actif, les panneaux ouverts et le pinceau reviennent tels quels ;
- cela prend moins de 5 secondes sur le cas d'essai, CBCT compris ;
- si la nouvelle version ne démarre pas, l'ancienne reste ouverte et intacte, et le dit ;
- rien du cas ne reste sur le disque ensuite, sauf la copie de sécurité d'un travail non enregistré.

Un add-on Blender est du texte relu à chaud. Ici, une pièce compilée changée dans un programme en marche pourrait lire le cas de
travers sans le dire. L'application passe donc le cas à une copie neuve d'elle-même, puis se retire.

Mesuré sur le cas d'essai : 2 secondes, écran identique au pixel près. Une version qui plante ou qui se bloque laisse l'ancienne en place.
Pour l'instant : on ne peut plus annuler un pas d'avant l'import du CBCT, ni plus de 50 pas ; le panneau « Imprimer » se referme ;
l'actualisation attend la fin d'un calcul, de l'IA ou d'un export, et refuse pendant la vérification d'une segmentation.
Pour préparer une nouvelle version : `bash distribution/mac.sh`. Une fenêtre ouverte depuis `dist` la voit d'elle-même.

**Publié le 2026-12-29** *(à la demande du chirurgien)* : dépôt `omfs-planner-app`, application Mac dans les Releases, page
`/application/` du site. Installer et mettre à jour : la même ligne de Terminal (`distribution/installer_mac.sh`). Nouvelle version :
changer le numéro dans `Info.plist`, `bash distribution/mac.sh`, `ditto -c -k --keepParent` vers `OMFS-Planner-Mac.zip` (nom fixe),
Release GitHub.

**Fabrication automatique par GitHub** *(proposée, pas faite)* :
1. on pousse une version étiquetée (par exemple `v0.3.0`) sur GitHub ;
2. GitHub fabrique l'application pour Mac et pour Windows, puis passe les tests ;
3. l'application affiche « Nouvelle version » et l'installe quand on accepte ; les cas ne bougent pas.

La différence avec Blender : l'add-on est du Python lu tel quel, alors que Rust doit être compilé, d'où l'étape 2.
**À régler avant** : le dépôt GitHub (public ou privé), la signature Apple et Windows (payante), et l'accord du chirurgien, car vérifier
s'il y a une nouvelle version est une connexion à Internet. Elle n'enverrait rien du cas.
