# Plan de construction

Version 2, 2026-12-29. **Étapes 1 à 7 construites, à essayer par le chirurgien** : ce qui manque ou reste à prouver est dans
`journal.md` et dans la colonne Statut de `registre.md`. `plan.md` dit où on va et pourquoi ; ce document dit dans quel
ordre on bâtit, morceau par morceau, et comment on prouve chaque morceau. Mêmes numéros d'étape que `plan.md`.

## En une page

On bâtit l'application en **51 morceaux**. Chacun ajoute un geste que tu peux essayer. On ne passe au suivant
que si le précédent est prouvé.

1. **Quatre essais jetables** (étape 1). Ils disent si Rust tient : la vue 3D, les coupes d'os, le pinceau, le
   double-clic sur Mac et Windows. Rien d'autre ne commence avant.
2. **Le socle** (étape 2). Ouvrir un cas, regarder, mesurer, annuler, enregistrer, retrouver.
3. **Une génioplastie planifiée** (étape 3), à partir de STL déjà segmentés. Mêmes chiffres que l'add-on.
4. **Un guide imprimé** (étape 4). C'est la première fois que l'application sert vraiment à quelque chose.
5. **Le CBCT et l'IA** (étape 5), puis **l'orthognathique** (6), **l'impression** (7) et **la distribution** (8).

Jusqu'à la fin de l'étape 5, la segmentation se fait encore avec l'outil actuel. L'add-on reste l'outil des vrais cas
pendant toute la construction.

**Les trois endroits les plus risqués** : le pinceau de sculpture sur un gros os (1c), les os segmentés qui ne sont pas
fermés (1b), et l'assise de l'occlusion (6.4), le plus gros calcul à réécrire.

**Ce que j'attends de toi** : les réponses de la section 12, puis un essai à la fin de chaque morceau.

## 1. Règles de construction

Un morceau est **fini** quand les cinq points sont vrais :
1. sa ligne existe au registre ;
2. sa vérification a été écrite avant le code, et elle passe ;
3. Cmd+Z le défait et Cmd+Shift+Z le refait ;
4. il se retrouve intact après avoir fermé et rouvert le cas ;
5. le chirurgien l'a essayé.

Un commit par fonction. Un morceau qui échoue à sa preuve ne se contourne pas : on corrige, ou on change le plan ici.

**Parité d'abord, nouveautés ensuite.** Les idées de `workflow.md` que l'add-on ne fait pas encore vont en section 10.

## 2. Organisation du code

Un seul dépôt, cinq parties. Une partie ne connaît que celles qui sont au-dessus d'elle.

| Partie | Contenu | Interdit |
|---|---|---|
| `kernel` | Géométrie et calculs : maillages entrent, maillages et chiffres sortent | Fenêtre, fichiers de cas, vocabulaire d'un cas |
| `plan` | Le cas : objets, rôles, repères, segments, recettes, commandes, valeurs par défaut, fichier `.omfs` | Fenêtre |
| `services` | DICOM, IA, PrusaSlicer, UVtools : lancés à part, avec progression et arrêt | Fenêtre |
| `cli` | Pas encore fait : les tests passent par le noyau et le serveur MCP | |
| `app` | Fenêtre, panneaux, outils à la souris, dessin 3D | Tout calcul géométrique |

S'ajoute `parite/` : les scripts qui font produire le corrigé par Blender 5.2.2 et l'add-on (section 4).

### Cinq décisions de fond *(proposé)*

Elles coûtent cher à changer plus tard ; elles se prennent donc avant l'étape 2.

1. **Annuler.** Le plan est une valeur qu'on ne modifie jamais sur place : chaque commande en produit une nouvelle, et les
   maillages inchangés sont partagés. Annuler, c'est reprendre la précédente. Un coup de pinceau ne garde que
   les points touchés.
2. **Recettes.** Un objet fabriqué garde ses étapes, pas seulement son résultat. Chaque étape est mise en mémoire et ne se
   recalcule que si quelque chose change avant elle.
3. **Retouche à la main.** Un coup de pinceau ne peut pas se recalculer. La retouche est donc une étape qui garde sa
   surface. Si on change une étape d'avant, l'application prévient et garde l'ancienne version ; rien ne se perd en silence.
   Les trous passent toujours après la retouche, comme aujourd'hui (« les trous gagnent toujours »).
4. **Fichier de cas.** Un `.omfs` est un zip : le plan en texte lisible, les maillages en binaire, un numéro de version.
   On écrit à côté, puis on remplace : une panne en plein enregistrement ne détruit jamais le cas. Un vieux fichier
   s'ouvre toujours ; un fichier trop récent est refusé avec un message.
5. **Calculs longs.** Chacun reçoit de quoi dire sa progression et de quoi s'arrêter. La fenêtre n'attend jamais.

## 3. Le noyau : une seule porte par opération

| Porte | Moteur *(proposé)* | Premier usage | Corrigé |
|---|---|---|---|
| Booléen | Manifold | 1b | Blender, Manifold et Exact |
| Réparer une copie : trous, miettes, arêtes partagées | À nous | 1b | `tooth_bone.py` : `clean`, `close_small_holes`, `split_shared_edges` |
| État : fermé, volume, pièces | À nous | 1b | `text_labels.print_check` |
| Rayon, point le plus proche | parry3d | 1a | BVH de Blender |
| Coupe par un plan, contours, surface remplie | À nous | 2.6 | `section_contours.py`, `slice_core.py` |
| Superposition rigide : points, puis surfaces | À nous | 3.1 | `registration.rigid_fit`, `icp` |
| Distance signée | parry3d | 3.5 | `distance_map.py`, `osteotomy.safety_rows` |
| Pinceaux | À nous | 1c | Mode Sculpture |
| Coque, dégagement, lissage | À nous | 4.2 | Solidify, Displace, Smooth |
| Remaillage et combinaison par grille | À décider à l'étape 4 | 4.4 | Remesh, OpenVDB |
| Remplir un contour, combler un trou | À décider à 4.5 | 4.5 | `trim.erase_and_fill`, `model_base.py` |
| Texte en volume | À décider à 4.10 | 4.10 | `text_labels.build` |
| Surface tirée d'un volume | À décider à 5.3 | 5.3 | `volume_scene.py` |
| Réduction de maillage | À décider à 5.3 | 5.3 | Decimate |
| Assise sous contraintes | À nous | 6.4 | `occlusion_seating.py` |

Composants candidats, existence et licence vues sur crates.io le 2026-12-28, **aucun essayé** : `spade` et `earcutr`
(remplissage), `ttf-parser` (texte), `meshopt` (réduction), `fast-surface-nets` (surfaces), `rfd` (choisir un fichier),
`zip`, `serde`, `rayon`. Licences MIT, Apache 2.0 ou ISC. Chacun entre dans `plan.md` seulement quand on s'en sert.

À savoir : egui 0.38 exige wgpu 30 ; la version 31, plus récente, ne va pas avec. On suit toujours celle d'egui.

## 4. Comment on prouve que c'est pareil

L'add-on et Blender 5.2.2 sont le **corrigé**. Trois niveaux :

1. **Formes synthétiques, automatique.** Un script construit les formes, lance Blender sans fenêtre, puis compare.
   Il refuse toute autre version que 5.2.2. Les maillages ne vont pas dans git (bloqués par `.gitignore`) : le script
   les refabrique. Seuls les chiffres attendus sont gardés dans git.
2. **Chiffres de l'add-on.** Les 107 tests de l'add-on servent de modèle : même situation, mêmes chiffres.
3. **Vrai cas, sur ton Mac seulement.** Le même cas ouvert dans les deux outils. Rien n'est copié dans le dépôt, ni
   maillage, ni capture, ni nom.

| Grandeur | Tolérance *(proposé, sauf la première)* |
|---|---|
| Surface après un booléen | 0,001 mm (règle du projet) |
| Volume | 0,01 % |
| Position calculée par une formule | 0,001 mm et 0,001° |
| Résultat d'une recherche par étapes (superposition, assise) | 0,02 mm et 0,02° |
| Coque, lissage, remaillage | À fixer pour chacun avant de l'écrire |

### Le cas des os ouverts

Constat du 2026-12-28 (`essais/parite_booleens/fermer.py`), sur une forme à laquelle il manque un triangle :
- Exact coupe, mais son résultat est **encore ouvert** ;
- fermer une copie puis couper avec Manifold donne un résultat **fermé** ;
- les deux surfaces concordent à 0,000001 mm près (mesuré aux sommets) ; la seule différence est le bouchon du trou.

La règle « même état ouvert ou fermé » ne peut donc pas valoir ici, et un résultat fermé est préférable pour imprimer.
Critère proposé pour ces cas : **0,001 mm partout sauf sur les bouchons ; résultat fermé ; nombre et surface des bouchons
affichés ; refus si un trou est trop grand.** Cette mesure prouve peu : un seul trou minuscule, rebouché par le triangle
même qu'on avait enlevé, et à 19 mm de la coupe. Les grands trous, et ceux que la coupe traverse, restent à
essayer : c'est le but de 1b.

Où l'add-on se sert d'Exact : **toujours** pour la coupe de génioplastie (`osteotomy.py`), pour le
renfort entre deux points (`pins.py`, avec une pièce qui peut se croiser elle-même) et pour la pièce test d'impression ;
en repli dans `analysis.py`, `bony_segments.py`, `ortho_osteotomy.py`, `trim.py` et `text_labels.py`.
**L'essai 1b conditionnait donc toute l'étape 3 : il est réussi** (section 5). Réparation légère puis Manifold remplacent Exact.

### Vitesse et poids, mesurés à chaque étape *(cibles proposées, sur ton Mac)*

| Mesure | Cible |
|---|---|
| Ouverture de l'application, sans cas | Moins de 2 s |
| Rotation avec 1,5 million de triangles | 60 images par seconde |
| Coup de pinceau, du geste à l'image | Moins de 33 ms |
| Trou de vis dans une mandibule | Moins de 0,5 s |
| Enregistrement automatique | Aucun arrêt visible |
| Poids de l'application, sans l'IA | Moins de 100 Mo |

## 5. Étape 1 : les quatre essais

Code jetable, dans `essais/`. Critère écrit d'avance ; le résultat s'inscrit dans le `LISEZMOI.md` de l'essai.
Ordre : 1b et 1a d'abord (indépendants), puis 1c dans la fenêtre de 1a, puis 1d.

**1a : réussi le 2026-12-28**, trois coupes comprises ; le chirurgien : « c'est naturel » (`essais/vue_3d/LISEZMOI.md`).

**1b : réussi le 2026-12-28** sur un vrai cas : au plus 0,0006 mm d'écart avec Exact, résultat toujours fermé, trous de 5 mm
rebouchés même traversés par la coupe, 0,24 s par coupe de mandibule (`essais/os_ouverts/LISEZMOI.md`). Reste à confirmer sur
d'autres cas.

**1c : réussi le 2026-12-28** : 4 ms en général sur 1,5 million de triangles, même effet que Blender à
0,007 mm près. Le chirurgien : « ça marche très bien » (`essais/vue_3d/LISEZMOI.md`).

**1d : réussi le 2026-12-28.** Mac : 12 Mo, ouverte en 0,5 à 1,2 s, rien à installer. Windows (machine virtuelle ARM) : un
fichier de 26 Mo, rien à installer. La coupe y était fausse à cause d'une fonction de Windows, remplacée depuis ; un vrai PC reste à
essayer avant l'étape 8 (`essais/double_clic/LISEZMOI.md`).

| # | Question | Réussi si | Si ça échoue |
|---|---|---|---|
| 1a | Une fenêtre egui avec vue 3D peut-elle être fluide et répondre comme Blender ? | 60 images/s avec 1,5 M de triangles ; tous les gestes du tableau de `plan.md` section 5, trackpad compris ; clic sur l'os exact à 0,01 mm ; toi : « c'est naturel » | Garder wgpu, changer la couche fenêtre ; sinon revenir au chemin Python |
| 1b | Peut-on couper de vrais os segmentés, même ouverts, sans Exact ? | Critère des os ouverts ci-dessus, y compris un trou traversé par la coupe ; 20 booléens de suite sur un guide synthétique : fermé, une pièce ; pièce qui se croise elle-même traitée ou refusée clairement | Reprendre le code Exact de Blender (permis par la GPL) ; en dernier recours, appeler Blender pour ces cas. L'étape 3 attend |
| 1c | Un pinceau Lisser et un pinceau Gonfler peuvent-ils suivre la main ? | Moins de 33 ms par coup, pinceau de 10 mm sur 1,5 M de triangles ; masque respecté ; annulation immédiate ; toi : « comme dans Blender » | Ne travailler que sur la région touchée, ou passer le calcul à la carte graphique |
| 1d | Le même code s'ouvre-t-il d'un double-clic sur Mac et sur Windows ? | S'ouvre sur les deux sans rien installer ; poids noté | Voir ce qui manque avant toute autre chose |

Deux remarques :
- **1c** : `plan.md` donne « retour au chemin Python » comme solution de rechange. Python serait plus lent encore pour la
  sculpture. La vraie rechange est celle du tableau.
- **1d** : sur un Mac Apple Silicon, la machine virtuelle est probablement un Windows ARM, alors que la plupart des PC
  sont x86-64. À vérifier ; on produira la version x86-64, et un vrai PC restera nécessaire avant l'étape 8.

**Porte de sortie** : les quatre essais réussis. Ensuite seulement, on écrit l'application.

## 6. Étape 2 : le socle

| # | Tu pourras | Sort | Source | À construire | Preuve |
|---|---|---|---|---|---|
| 2.1 | Ouvrir l'application et y glisser des STL, OBJ, PLY ; les voir au bon endroit | Identique | `mesh_io.py`, `scene_setup.py`, `ops_import.py` | Squelette des cinq parties, lecture et écriture, vue 3D | Relu après écriture : mêmes coordonnées ; comme `test_import_case` |
| 2.2 | Annuler et refaire n'importe quoi | Identique | - | Plan, commandes | 1 000 actions au hasard, annulées puis refaites : même plan |
| 2.3 | Choisir un objet, le voir selon son rôle (couleur, œil, cadenas, transparence), le déplacer par ses poignées | Identique | `roles.py`, `locking.py`, `movement_gizmos.py` | Rôles, sélection, poignées, protection des CBCT | Comme `test_role_from_filename` ; un os verrouillé ne bouge par aucun chemin |
| 2.4 | Enregistrer, fermer, retrouver ; ne rien perdre en cas de panne | Remplacé | - | Fichier `.omfs`, sauvegarde automatique | Aller-retour identique ; programme tué en plein enregistrement : le cas s'ouvre |
| 2.5 | Voir de face, de profil, par-dessous, du dessus ; mesurer | Identique | `view.py`, `measure.py` | Vues cliniques, mesure | Distances connues sur une forme ; comme `test_measurements` |
| 2.5b | Double-cliquer une vue (3D ou coupe) : elle prend toute la place des vues ; un autre double-clic ramène l'affichage d'avant. Aussi Ctrl + Espace, comme dans Blender, même avec un outil en main | Simplifié | Demande du chirurgien (2026-12-29) | Vues | Les quatre vues : le panneau de droite ne bouge pas ; au retour, mêmes cadres au pixel près, même viseur, même objet choisi, même zoom. Un glisser, ou un double-clic avec un outil ou un pinceau en main, n'agrandit rien |
| 2.6 | Passer une coupe dans le cas et voir les contours de tous les objets | Identique | `section.py`, `section_contours.py` | Coupe par un plan | Aires de formes connues ; comme `test_section_contours` |
| 2.7 | Ouvrir un cas venu de l'add-on | Remplacé | Demande à l'add-on (section 11) | Lecture de l'export | Un cas synthétique exporté : mêmes positions, rôles, repères |
| 2.8 | Laisser un agent IA voir la vue, lire l'état du cas et lancer les mêmes commandes que toi | Remplacé | Demande du chirurgien (2026-12-28) ; Blender le fait par `blender-mcp` | Serveur MCP local (voir ci-dessous) | Désactivé : rien n'écoute. Activé : chaque commande de l'agent s'annule par Cmd+Z et donne le même plan que par l'interface |

**Le serveur MCP (2.8).**
- **Désactivé par défaut**, à activer pour la séance ; un témoin reste visible tant qu'il est actif.
- **Local seulement** : il n'accepte que cet ordinateur, avec une clé. Elle reste la même d'une séance à l'autre, dans un fichier que seul ton compte peut lire : un assistant branché une fois retrouve la fenêtre.
- **Trois capacités** : capturer la vue, lire l'état du cas, exécuter une commande. Il passe par la même liste de commandes
  annulables que l'interface : aucun accès direct au noyau, aux fichiers ou à du code libre.
- Un os verrouillé reste verrouillé pour l'agent aussi.
- **Attention** : le serveur est local, mais un agent comme Claude envoie ce qu'il voit à un service en ligne. L'activation
  le dit clairement. À réserver aux cas anonymisés, sinon la règle « rien ne quitte l'ordinateur » n'est plus respectée.

**Essai de fin d'étape** : ouvrir un cas, le regarder, mesurer, fermer, retrouver.

## 7. Étape 3 : planifier une génioplastie

Départ : des STL déjà segmentés. Tous les chiffres s'affichent en mots cliniques.

| # | Tu pourras | Sort | Source | À construire | Preuve |
|---|---|---|---|---|---|
| 3.1 | Superposer l'empreinte sur les dents du CBCT, voir l'erreur, canner la position zéro | Identique | `registration.py` | Superposition rigide, carte d'erreur | Déplacement connu retrouvé ; comme `test_registration` et `test_freeze_teeth_position` |
| 3.2 | Donner aux dents du CBCT la vraie forme des couronnes | Identique | `crown_fusion.py` | Greffe des triangles de l'empreinte | Couronne identique, racine intacte, résultat fermé ; comme `test_fuse_cbct_crowns_onto_scan` |
| 3.3 | Placer les repères, un clic après l'autre (ceux de l'IA : écartés le 2026-12-29) | Identique | `landmarks.py`, `point_balls.py` | Repères nommés, vert ou orange | Comme `test_place_landmark` ; un repère placé à la main n'est jamais remplacé |
| 3.4 | Construire Francfort et le plan médian | Identique | `reference_frame.py` | Repère clinique | Comme `test_frame_follows_head_rotation` |
| 3.5 | Placer la coupe, voir la distance au nerf et aux racines, couper | Simplifié | `osteotomy.py`, `osteotomy_gizmos.py` | Coupe, distances de sécurité | Volume du segment égal à celui de l'add-on ; distances à 0,01 mm |
| 3.6 | Avancer, monter, tourner le segment, à la souris ou au clavier | Identique | `movement.py`, `movement_gizmos.py` | Six chiffres, pivot, poignées | Comme `test_segment_movement` et `test_movement_on_osteotomy_plane` ; « Retour préop » exact |
| 3.6b | Pendant qu'on déplace le menton : son fantôme à la position de départ, et la mandibule légèrement transparente ; celle-ci aussi pendant qu'on place des vis | Simplifié | Demande du chirurgien (2026-12-29) | Aides visuelles | Fantôme de la couleur du segment, à sa position préop exacte ; rien si le segment n'a pas bougé, si le mouvement est verrouillé ou dans un autre panneau. Rien de tout ça n'est un objet du cas |
| 3.7 | Placer les vis bicorticales en deux clics, avec leur longueur | Identique | `screws.py` | Vis sur l'os, bouts qui glissent | Comme `test_bicortical_screws` |
| 3.7b | Voir la vis, le tube d'irrigation ou le renfort se former sous la souris entre le premier et le deuxième clic | Identique | `screws.py`, `sleeves.py` ; demande du chirurgien (2026-12-29) | Aides visuelles | La forme montrée a les bouts et le diamètre de celle que le clic crée ; une image suit la souris en moins de 33 ms sur le cas |
| 3.8 | Voir les écarts et les contacts en couleur, et sortir une image | Simplifié | `distance_map.py`, `analysis.py`, `snapshot.py` | Carte de distance, volume commun, image | Comme `test_distance_map` et `test_section_overlap_and_intersection` |

**Essai de fin d'étape** : la même génioplastie dans les deux outils, chiffres côte à côte.

## 8. Étape 4 : fabriquer le guide

| # | Tu pourras | Sort | Source | À construire | Preuve |
|---|---|---|---|---|---|
| 4.1 | Peindre une zone sur l'os visible, l'agrandir, la rétrécir | Simplifié | `guide_workshop.py` (zones) | Zones, pinceau qui ne prend que ce qu'on voit | Le fond d'une fissure n'est jamais pris |
| 4.2 | En faire une coque : jeu de 0,10 mm, épaisseur de 3 mm, bord net sur la coupe | Simplifié | `guide_workshop.py` | Coque, dégagement, lissage de l'extérieur | Jeu et épaisseur mesurés partout ; intrados intact, comme `test_smooth_outside_keeps_intrados` |
| 4.3 | Voir la liste des étapes de la pièce, en changer une, en retirer une | Remplacé | Remplace le Méga Boolean, `tidy.py` | Recettes, ordre automatique | Même pièce que l'add-on ; comme `test_boolean_order` et `test_applied_hole_wins_over_a_later_union` |
| 4.4 | Sculpter : Lisser, Aplatir, Ajouter, Gonfler, Tirer, avec l'intrados protégé | Identique | `guide_workshop.py` (sculpture) | Pinceaux de 1c, masque, étape « retouche » | Aucun point masqué ne bouge ; annulation par coup ; toi : même main |
| 4.5 | Choisir des faces, effacer, combler, boucher, densifier | Simplifié | `trim.py`, `guide_workshop.py` | Sélection sans « mode », rapiéçage | Le bord ne bouge pas ; comme `test_erase_and_fill` |
| 4.6 | Trancher une pièce d'un trait | Identique | `trim.py` | Coupe plane | Comme `test_plane_cut` |
| 4.7 | Poser manchons, trous de fixation et d'irrigation | Identique | `sleeves.py`, `cylinders.py` | Cylindres ajustables, axe de la vis | Comme `test_sleeves_on_screws_and_mega_boolean` |
| 4.8 | Faire suivre le guide avec le segment, puis poser pins, bras, appuis, renforts | Identique | `pins.py`, `movement.py` | Pièces générées, butée sur le plan de coupe | Comme `test_pins`, `test_pin_braces`, `test_bone_rest_block`, `test_reinforcement_between_two_points` |
| 4.8b | Rien de ce qu'on ajoute au guide (manchon, pin, renfort, texte) ne dépasse vers l'os : l'os, agrandi du jeu, en est retiré tout seul | Simplifié | Demande du chirurgien (2026-12-29) | Recettes | Un tube enfoncé dans l'os : l'intrados ne bouge pas de 0,001 mm et aucune matière n'est à moins du jeu de l'os ; le trou du manchon reste ouvert ; mêmes chiffres qu'avant pour les pièces qui ne dépassent pas |
| 4.9 | Faire la chape sur les dents | Identique | `splint.py` (chape) | Bloc le long de l'arcade, empreinte sans contre-dépouille | Jeu de 0,10 mm ; comme les tests `test_splint_*` |
| 4.10 | Graver un texte | Identique | `text_labels.py` | Texte posé sur la surface | Comme `test_text_follows_a_curved_part` ; au moins 0,5 mm sous la gravure |
| 4.11 | Exporter une pièce vérifiée d'elle-même | Simplifié | `text_labels.py` | Contrôle automatique, STL en coordonnées du patient | Une pièce ouverte est signalée, jamais exportée en silence |
| 4.12 | Faire un modèle dentaire avec base et contrôle du bite, et unir dents et os | Identique | `model_base.py`, `tooth_bone.py` | Base, barre, contrôle du bite, remplissage entre racines et os | Aucun point des dents retiré ; comme `test_model_base_*`, `test_bite_check`, `test_tooth_bone_merge` |

La chape passe de l'étape 6 à l'étape 4 : le guide de positionnement de la génioplastie en a besoin. Le splint, lui, reste
à l'étape 6.

**Essai de fin d'étape** : un guide et sa chape, imprimés avec la chaîne actuelle, emboîtés et essayés sur un modèle.

## 9. Étapes 5 à 8

Ces morceaux sont moins détaillés exprès : on les précisera à la fin de l'étape 4, avec ce qu'on aura appris.

### Étape 5 : du CBCT au plan

| # | Tu pourras | Sort | Source | Preuve |
|---|---|---|---|---|
| 5.1 | Glisser un CBCT (dossier, fichier, export de l'hôpital) et le voir | Identique | `dicom_input.py` | Mêmes volumes et mêmes positions ; cas de `test_dicom_input.py` |
| 5.2 | Parcourir les trois coupes, avec contours et repères, et y placer un repère | Identique | `slice_core.py`, `slice_viewer.py` | Sphères connues à un demi-voxel ; comme `test_slice_core.py` |
| 5.3 | Régler le seuil, ranger ou supprimer un morceau, importer | Identique | `volume_scene.py`, `volume_ui.py` | Comme `test_volume_segmentation_workspace` |
| 5.4 | Démarrer un cas : segmentation en arrière-plan (peau et voies aériennes : 5.5c) | Simplifié | `new_case.py`, `anatomy.py`, `landmarks_ai.py`, Segmentator | Mêmes fichiers que l'outil actuel ; fermer l'application n'arrête pas l'IA |
| 5.5 | Obtenir la mandibule ajustée aux unités Hounsfield | Identique | `mandible_fusion.py`, `mandible_hu.py` | Comme `test_mandible_from_hounsfield` |
| 5.5b | La même, à partir de n'importe quelle mandibule du plan (STL compris) | Simplifié | les mêmes | Loin des dents : 95 % de la surface à 0,1 mm de celle de l'add-on, et à 0,2 mm du bord de l'os dans le CBCT. À moins de 1 mm des dents : à 0,1 mm de l'originale. Dents, canal et CBCT inchangés. Annuler, « Revenir » et le fichier rendent l'originale exacte. Une coupe déjà faite est refaite avec ses mouvements. **Mesuré le 2026-12-29 (un cas, surface extérieure, 95 %)** : add-on 0,05 mm, atteint ; près des dents 0,11 mm, à peine dépassé ; CBCT 0,37 mm, **pas atteint** (corps 0,06, branche 0,42, condyles et coronoïdes 0,52 ; écart médian 0,02 à 0,06, contre 0,10 à 0,21 avant) |
| 5.5c | Peau et voies aériennes par unités Hounsfield, sans IA | Remplacé | Demande du chirurgien (2026-12-29) ; `anatomy.py` pour la définition : le pharynx, sans l'air de la bouche ni du nez | Synthétique : peau fermée, volume à 1 %, bord à 0,1 mm, narines et bouche bouchées ; pharynx à 3 %, bouche exclue, même rétréci au milieu. Sur le cas : une seule pièce chacune, fermée ; volume des voies aériennes à 10 % de celui de l'IA ; moins de 30 s ; annuler rend l'état d'avant. **Mesuré le 2026-12-29** : synthétique atteint ; sur le cas, 1 s, une seule pièce fermée chacune, pharynx 35,0 cm³ contre 35,7 pour l'IA ; peau du devant à 0,03 mm du bord de l'image (médiane), 0,18 mm à 95 % |
| 5.6 | Faire la même chose sous Windows | Remplacé | `install.py` | Un CBCT synthétique traité de bout en bout sur un PC |

L'IA reste le programme Python actuel. Seul son installateur change pour Windows.
**Essai de fin d'étape** : une génioplastie du CBCT au guide exporté, sans ouvrir Blender. C'est la première moitié du but.

### Étape 6 : orthognathique

| # | Tu pourras | Sort | Source | Preuve |
|---|---|---|---|---|
| 6.1 | Dessiner et séparer un Le Fort I et une BSSO | Identique | `ortho_osteotomy.py`, `ortho_ui.py` | Volumes des segments égaux ; « coupe incomplète » signalée |
| 6.1b | BSSO : points orange en haut (entrée) et au bord inférieur (sortie) ; entre les deux, le trait passe tout seul au milieu de l'épaisseur de l'os | Simplifié | Demande du chirurgien (2026-12-29) | Le trait passe par les points cliqués ; sur un os de forme connue, à 0,5 mm du milieu à mi-hauteur ; jamais plus près des dents que la distance réglée ; deux segments du premier coup ; sans point en bas, le trait d'avant, inchangé |
| 6.1c | Voir le trait de Le Fort et de BSSO se former sous la souris avant de cliquer | Simplifié | Demande du chirurgien (2026-12-29) | Le trait montré est celui que le clic crée ; une image en moins de 33 ms sur le cas |
| 6.2 | Bouger le Le Fort avec ses dents, voir les points et le plan occlusal | Identique | `ortho_movement.py` | Comme `test_lefort_movement` |
| 6.3 | Suivre SNA, SNB, ANB, plan occlusal et cant en direct | Identique | `cephalometry.py`, `cephalometry_table.py` | Comme `test_cephalometry_live` |
| 6.4 | Asseoir l'arcade du haut : ressorts, limites, carte des contacts | Identique | `occlusion.py`, `occlusion_prepare.py`, `occlusion_seating.py` | Comme `test_occlusion_springs_and_overlap` et `test_occlusion_anterior_limit` ; limites jamais dépassées |
| 6.4b | Ressorts des molaires créés à partir des repères 16-46 et 26-36 | Simplifié | Demande du chirurgien (2026-12-29) | Le ressort naît dès que ses deux points et les deux empreintes sont en place, peu importe l'ordre ; ses bouts sont sur l'empreinte. Point à plus de 2 mm de l'empreinte : aucun ressort, et la raison. Déplacer le point déplace le ressort, même après l'assise ; annuler défait les deux |
| 6.5 | Faire l'occlusion segmentaire et la reporter sur l'os | Identique | `occlusion_segments.py`, `occlusion_segment_seat.py`, `bony_segments.py` | Aucune surface perdue à la séparation ; comme `test_segmental_cut_candidates` |
| 6.6 | Valider l'occlusion ; la mandibule suit le Le Fort | Identique | `occlusion_record.py`, `mandible_snap.py` | Comme `test_mandible_snap` |
| 6.7 | Ouvrir et fermer autour des condyles | Identique | `condyle.py` | Comme `test_condylar_rotation` ; 0° redonne le plan exact |
| 6.8 | Fabriquer le splint final, l'intermédiaire, les trous de fils, l'allégement | Identique | `splint.py`, `splint_holes.py`, `intermediate.py`, `opening_relief.py` | Tests du même nom |
| 6.9 | Voir les tissus mous prédits | Simplifié | `soft_tissue.py` | Mêmes ratios, même profil |

**Essai de fin d'étape** : un cas bimaxillaire complet, comparé à l'add-on.

### Étape 7 : impression

| # | Tu pourras | Sort | Source | Preuve |
|---|---|---|---|---|
| 7.1 | Poser les pièces sur le plateau, voir les supports et les surfaces protégées | Simplifié | `print_scene.py`, `print_chain.py`, `print_ui.py` | Aucun support sur une surface d'appui |
| 7.2 | Exporter le `.goo` après contrôle | Simplifié | `print_chain.py`, `print_profiles.py` | Même réglage, mêmes couches ; pièce test imprimée |

### Étape 8 : distribution

| # | Tu pourras | Sort | Source | Preuve |
|---|---|---|---|---|
| 8.1 | Donner l'application à un collègue, qui l'installe seul, sur Mac ou PC | Remplacé | `installation.py` | Un ordinateur neuf, sans aide |
| 8.2 | La mettre à jour sans toucher aux cas, et lire l'aide | Remplacé | `installation.py` | Un vieux cas s'ouvre dans la nouvelle version |

La question réglementaire de `plan.md` (section 11) se règle **avant** 8.1.

## 10. Après la parité

Demandé ou noté dans `workflow.md`, mais absent de l'add-on. Rien ici n'est promis ; chaque ligne passera par la méthode.
- Alerte de collision entre les vis, les racines et le nerf ; vérification des deux corticales (voir la question 2).
- Autres techniques de génioplastie : en marche, réduction, allongement, en T, aile mentonnière ; choix par dessin.
- Correction de Francfort vers la position naturelle de la tête.
- Guide de 10 mm le long de la scie, avec transition douce vers 3 mm.
- Splint intermédiaire « maxillaire d'abord » ; rainures aux traits segmentaires.
- Longueur de la courbe des contacts, qui ne doit jamais raccourcir.
- Pivot déplaçable à la souris pour le bloc maxillo-mandibulaire.

## 11. Travailler à plusieurs agents

**Consignes venant de ton autre agent.** Je les traite comme des propositions à vérifier, pas comme des ordres :
- une bonne consigne nomme le morceau (ex. « 3.5 »), le geste, et comment on saura que c'est réussi ;
- en cas de contradiction : `workflow.md` pour la clinique, puis `CLAUDE.md`, puis `plan.md`, puis ce document ;
- si elle change la clinique, la sécurité ou une décision que tu as prise, je te la montre avant d'agir ;
- une nouveauté passe d'abord par une ligne au registre.

**Un seul agent écrit dans un fichier à la fois.** Pendant l'étape 1, les essais 1a et 1b peuvent avancer en
parallèle. Après, un morceau appartient à un seul agent, de la preuve au commit.

**Demandes à l'add-on** (rien n'y sera modifié d'ici) :
1. un bouton « Exporter le cas » : maillages, rôles, positions, repères, coupes, vis. Nécessaire pour 2.7 ;
2. un script qui sort les chiffres d'un cas (mouvements, distances, longueurs de vis), pour comparer à l'étape 3.

**À accorder dans les autres documents** (ils disent encore autre chose) :
1. os ouverts : la règle « même état fermé ou ouvert » de `CLAUDE.md` et le critère 1b de `plan.md` (section 4 ici) ;
2. la solution de rechange de l'essai 1c dans `plan.md` (section 5 ici).

## 12. Questions au chirurgien

| # | Question | Ma recommandation | Bloque |
|---|---|---|---|
| 1 | Est-ce que je peux lire un vrai cas sur ce Mac pour l'essai 1b, sans rien copier dans le dépôt ? Lequel ? | Oui, un cas anonymisé dont la mandibule n'est pas fermée | 1b |
| 2 | Alerte quand une vis passe trop près d'une racine ou du nerf : dès l'étape 3, ou après la parité ? | Dès l'étape 3 : la mesure de distance y existe déjà et c'est une question de sécurité | 3.7 |
| 3 | Marges à confirmer avec un superviseur : 4 mm du nerf, 3 mm des racines, 0,5 mm d'erreur de superposition | Garder ces valeurs, affichées « à confirmer », et les valider avant le premier vrai cas | Usage clinique |

Tout le reste a une réponse provisoire dans ce document et peut avancer sans toi.
