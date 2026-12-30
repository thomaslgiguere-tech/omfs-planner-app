# Registre : ce qui est à faire et comment

Une ligne par élément. **Sort** : Identique, Simplifié, Remplacé, Écarté (voir CLAUDE.md). Le sort est une proposition
tant que le statut n'est pas « décidé ». **Statuts** : à planifier → décidé → en cours (ou partiel) → à essayer → fait.
**Étape** : numéro dans `plan.md`, détaillé en morceaux dans `construction.md`. **Source** : module de `../omfs-planner/extension/omfs_planner/`.

Au 2026-12-29, presque tout est construit et **à essayer** par le chirurgien. « Partiel » et « à planifier » disent ce qui manque.
Les points à confirmer sont dans `journal.md`.

## Cadre de l'application

| Élément | Sort | Étape | Source ou remarque | Statut |
|---|---|---|---|---|
| Fenêtre, menus, panneaux | Remplacé | 1-2 | `ui.py`, `ortho_ui.py`, `volume_ui.py`, `print_ui.py` ; une étape à la fois | à essayer |
| Navigation 3D | Identique | 1 | `view.py` ; tableau dans plan.md ; dans le doute, Blender | fait (essai 1a) ; à reprendre dans l'application |
| Vues cliniques (face, profils, sous-mentale, vertex) | Identique | 2 | `view.py` | à essayer |
| Double-clic (ou Ctrl + Espace) sur une vue : elle prend la place des quatre ; encore : retour exact | Simplifié | 2 | Demande du chirurgien (2026-12-29) | à essayer |
| Rôles, couleurs, cadenas, œil | Identique | 2 | `roles.py`, `locking.py` | à essayer |
| Sélection et poignées de déplacement | Simplifié | 2 | `movement_gizmos.py` ; seules les poignées, G et R déplacent | à essayer |
| Annuler, refaire | Identique | 2 | Aussi dans l'atelier et la sculpture | à essayer |
| Serveur MCP local, désactivé par défaut : vue, état du cas, commandes annulables | Remplacé | 2 | Demande du chirurgien (2026-12-28) ; morceau 2.8 de `construction.md` ; remplace `blender-mcp` | à essayer |
| Fichier de cas, sauvegarde automatique | Remplacé | 2 | Remplace le .blend | à essayer |
| Question avant de fermer, Cmd+Q compris ; copie retrouvée après une panne | Remplacé | 2 | `recover.rs` ; ajouté le 2026-12-29 | à essayer |
| « Actualiser » : passer à la nouvelle version sans perdre sa place | Remplacé | 2 | Demande du chirurgien (2026-12-29) ; remplace « Reload Scripts » ; `refresh.rs` ; critères dans plan.md, section 13 | à essayer |
| Modules : cacher les groupes de panneaux inutiles | Remplacé | 2 | Demande du chirurgien (2026-12-28) ; plan.md, section 13 | à essayer |
| Aides visuelles seulement pendant leur outil (repères, poignées, tableaux) | Remplacé | 2 | Demande du chirurgien (2026-12-28) | à essayer |
| Export d'un cas depuis l'add-on | Remplacé | 2 | À coder côté add-on, avec accord | à planifier |
| Import et export STL, OBJ, PLY | Identique | 2 | `mesh_io.py` ; coordonnées brutes | à essayer |
| Dossier de STL segmentés, glisser-déposer, rôle selon le nom | Identique | 2 | `ops_import.py`, `scene_setup.py`, `roles.py` | à essayer |
| Valeurs par défaut, au même endroit | Identique | 2 | `params.py` ; valeurs « à confirmer » affichées comme telles | à essayer |
| Mesures point à point | Identique | 2 | `measure.py` | à essayer |
| Coupe et analyse, contours, tranche | Identique | 2-3 | `section.py`, `section_contours.py` | à essayer |
| Carte de distance, volume commun | Simplifié | 3 | `distance_map.py`, `analysis.py` | à essayer |
| Capture d'image | Identique | 3 | `snapshot.py` | à essayer |
| Outils utilisés rangés | Remplacé | 4 | `tidy.py` ; la recette les remplace | à essayer |
| Éditeur de nodes, matériaux, rendu, animation | Écarté | - | | - |
| Mode Développeur | Écarté | - | Remplacé par un journal d'erreurs | - |

## Noyau géométrique

| Élément | Sort | Étape | Source ou remarque | Statut |
|---|---|---|---|---|
| Booléens, solveur Manifold | Identique | 1 | Essai réussi sur formes synthétiques, aussi depuis Rust | à essayer |
| Au démarrage, faire quelques coupes de volume connu ; si une est fausse, bloquer les coupes et le dire | Remplacé | 2 | Essai 1d (2026-12-28) : a détecté une coupe fausse sous Windows | à essayer |
| Fonction `remquo` à nous, à la place de celle de Windows | Remplacé | 2 | `essais/vue_3d/src/remquo.rs` ; sans elle, les cylindres sortent tordus sous Windows ARM | à essayer |
| Booléens sur maillage ouvert (Exact) | Remplacé | 1 | `osteotomy.py`, `ortho_osteotomy.py`, `trim.py`, `text_labels.py`, `analysis.py`, `bony_segments.py` ; trois options dans plan.md | à essayer |
| Booléens Exact : renfort entre deux points, pièce test | Remplacé | 1, 4, 7 | `pins.py` (pièce qui peut se croiser elle-même), `print_scene.py` | à essayer |
| Rayons, point le plus proche | Identique | 1 | BVH de Blender | à essayer |
| Épaisseur, dégagement, lissage, remesh | Identique | 4 | Modificateurs ; parité à définir pour chacun | à essayer |
| Grilles de distance (OpenVDB) | Remplacé | 4-5 | À écrire ou à lier ; voir plan.md | à essayer |
| Réduction de maillage | Identique | 5 | Modificateur Decimate | à planifier |
| Vérification avant impression | Simplifié | 4 | Automatique plutôt qu'un bouton | à essayer |

## Planification

| Élément | Sort | Étape | Source | Statut |
|---|---|---|---|---|
| Recalage des empreintes, position zéro | Identique | 3 | `registration.py` | à essayer |
| Couronnes de l'empreinte sur les dents CBCT | Identique | 3 | `crown_fusion.py` | à essayer |
| Repères céphalométriques : liste du chirurgien (2026-12-29), placés à la main | Simplifié | 3 | `landmarks.py`, `point_balls.py` | à essayer |
| Placer, voir et glisser un repère dans une coupe | Identique | 3 | Demande du chirurgien (2026-12-29) | à essayer |
| Importer des repères (JSON) ; repères par IA | Écarté | 3 | Demande du chirurgien (2026-12-29) : mal placés | écarté |
| Ressorts d'occlusion créés à partir des cuspides 16, 26 et des fosses 46, 36 | Simplifié | 6 | Demande du chirurgien (2026-12-29) | à essayer |
| Seuils et lissages par défaut de la segmentation : 20, 43, 40, 40 % ; dents lissées à 10 | Remplacé | 5 | Demande du chirurgien (2026-12-29) | à essayer |
| Repère clinique | Identique | 3 | `reference_frame.py` | à essayer |
| Ostéotomie de génioplastie | Simplifié | 3 | `osteotomy.py`, `osteotomy_gizmos.py` | à essayer |
| Mouvement du segment, 6 degrés | Identique | 3 | `movement.py` | à essayer |
| Fantôme du menton à la position de départ, mandibule légèrement transparente pendant le mouvement et les vis | Simplifié | 3 | Demande du chirurgien (2026-12-29) | à essayer |
| Le guide de coupe suit le segment | Identique | 4 | `movement.py` | à essayer |
| Vis bicorticales | Identique | 3 | `screws.py` | à essayer |
| Aperçu sous la souris entre deux clics : vis, tube d'irrigation, renfort ; une ligne pour le texte et les ressorts | Identique | 3 et 4 | `screws.py`, `sleeves.py` | à essayer |
| Tissus mous | Simplifié | 6 | `soft_tissue.py` | à essayer ; chiffres pas comparés |
| Le Fort I, BSSO | Identique | 6 | `ortho_osteotomy.py`, `ortho_movement.py` | à essayer |
| BSSO : points orange en haut et au bord inférieur ; entre les deux, le trait passe au milieu de l'épaisseur de l'os | Simplifié | 6 | Demande du chirurgien (2026-12-29) | à essayer |
| Aperçu du trait de Le Fort et de BSSO sous la souris | Simplifié | 6 | Demande du chirurgien (2026-12-29) | à essayer |
| Occlusion, ressorts, assise | Remplacé | 6 | `occlusion*.py` ; demande du chirurgien (2026-12-30) : le plus de contact, stable, surplomb positif ; `essais/occlusion_seule`, journal, section Y | à essayer |
| Surplomb horizontal et vertical des incisives, affiché après l'assise | Simplifié | 6 | Demande du chirurgien (2026-12-30) | à essayer |
| Traits proposés à partir des dents seules, sans gencive ni palais (occlusion et modèles) | Remplacé | 4 et 6 | Demande du chirurgien (2026-12-30) ; `essais/occlusion_seule` | à essayer |
| Occlusion segmentaire, report sur l'os | Identique | 6 | `occlusion_segments.py`, `bony_segments.py` | à essayer |
| Occlusion validée, mandibule qui suit le Le Fort | Identique | 6 | `occlusion_record.py`, `mandible_snap.py` | à essayer |
| Rotation condylienne ; l'os se tire comme une poignée | Identique | 6 | `condyle.py` | à essayer |
| Céphalométrie en direct, tableau dans la vue | Identique | 6 | `cephalometry.py`, `cephalometry_table.py` | à essayer |

## Atelier

| Élément | Sort | Étape | Source | Statut |
|---|---|---|---|---|
| Peindre une zone, en faire une coque | Simplifié | 4 | `guide_workshop.py` ; essai `parite_guide` | à essayer ; mêmes chiffres que Blender |
| Encercler la zone par des points reliés | Remplacé | 4 | Demande du chirurgien ; même courbe que l'arcade (`outline.rs`) | à essayer |
| Bord de coupe du guide, lissage de l'extérieur seulement | Identique | 4 | `guide_workshop.py` | à essayer |
| Sculpture : Smooth, Flatten, Clay Strips, Inflate, Grab, masque | Identique | 1, 4 | Ces pinceaux seulement | à essayer |
| Zone du pinceau visible sur la surface ; choix Sphère (Blender) ou Surface (Meshmixer, ne traverse pas une paroi mince) | Remplacé | 1, 4 | Demande du chirurgien (2026-12-28) ; essai `vue_3d` | fait |
| Intrados masqué à 100 % automatiquement avant de sculpter un guide | Identique | 4 | `guide_workshop.py` ; confirmé par le chirurgien (2026-12-28) | à essayer |
| Contrôle qu'une surface sculptée ne se croise pas, avant l'export | Remplacé | 4 | Confirmé par le chirurgien (2026-12-28) ; `essais/os_ouverts/src/crossing.rs` | à essayer |
| Montrer le maillage : arêtes et sommets, d'une touche | Simplifié | 2 | Demande du chirurgien (2026-12-28) ; essai `vue_3d` | fait |
| Sélection de faces : pinceau, lasso, liée, par angle | Simplifié | 4 | Sans « mode Édition » | à essayer |
| Effacer et combler, densifier, boucher | Identique | 4 | `trim.py` | à essayer |
| Coupe plane | Identique | 4 | `trim.py` | à essayer |
| Manchons, trous de fixation et d'irrigation | Identique | 4 | `sleeves.py` ; essai `parite_guide` | à essayer ; mêmes chiffres que Blender |
| Intrados protégé : ce qu'on ajoute au guide est coupé tout seul là où il dépasse vers l'os | Simplifié | 4 | Demande du chirurgien (2026-12-29) | à essayer |
| Pins, bras, renforts | Identique | 4 | `pins.py` ; essai `parite_guide` | à essayer ; mêmes chiffres que Blender |
| Méga Boolean | Remplacé | 4 | La recette fait l'ordre toute seule | à essayer |
| Texte gravé ou en relief | Identique | 4 | `text_labels.py` | à essayer |
| Base de modèle | Identique | 4 | `model_base.py` | à essayer |
| Couper un modèle du haut en segments : traits proposés ou libres, vus de dessus, segments fermés | Identique | 4 | Demande du chirurgien (2026-12-30) ; mini OMFS Planner pour DO 0.2.0, `segments.py` ; parité dans `essais/parite_segments` ; journal, section U | à essayer |
| Exporter tous les modèles et segments d'un coup, chaque fichier relu | Identique | 4 | Même demande ; `export.py` du mini planner ; journal, section U | à essayer |
| Utiliser un STL déposé comme empreinte, haut ou bas au choix, taille inhabituelle signalée | Simplifié | 4 | Même demande ; `scans.py` du mini planner | à essayer |
| Contrôle de l'occlusion avec le STL « bite » | Identique | 4 | `model_base.py` | à essayer sur un vrai bite |
| Fusion dents + os | Identique | 4 | `tooth_bone.py` | à essayer |
| Cylindres ajustables | Identique | 4 | `cylinders.py` ; formes du Mode création (cylindre, bloc, sphère), dimensions tapées | à essayer |
| Mode création libre : tous les outils d'emblée, sur n'importe quel objet ou STL ; module « Guides et atelier » | Remplacé | 4 | Demande du chirurgien (2026-12-29) ; `guide_workshop.py`, Meshmixer | à essayer |
| Union qui ferme les fentes : combler, rapprocher ou laisser ; pièces reprenables ; soustraire ; garder le commun | Remplacé | 4 | Demande du chirurgien ; `plan::studio`, preuves sur formes synthétiques | à essayer |
| Socle sous une pièce, zone poussée ou creusée, coque sur une zone, deux moitiés d'une coupe | Simplifié | 4 | `plan::studio` | à essayer |
| Nettoyer un maillage : réparer, remettre à l'endroit, alléger, refaire | Simplifié | 4 | `plan::studio` | à essayer |
| Séparer les pièces d'un STL qui contient toute une scène (comme « Separate Shells » de Meshmixer) | Simplifié | 4 | `plan::studio`, `kernel::topology` | à essayer |
| Sangle : bande plate ou ronde qui suit la surface en passant par des points, ouverte ou en boucle | Simplifié | 4 | Proposition de la session de l'add-on, acceptée par le chirurgien (2026-12-29) ; journal, section R | à essayer |
| Miroir d'une pièce : plan médian du cas, sinon trois clics ; une copie | Simplifié | 4 | Proposition de la session de l'add-on, acceptée par le chirurgien (2026-12-29) ; journal, section R | à essayer |
| Arrondi des bords du cylindre et du bloc (0 = comme aujourd'hui) | Simplifié | 4 | Proposition de la session de l'add-on, acceptée par le chirurgien (2026-12-29) ; journal, section R | à essayer |
| Enveloppe : coque lisse autour d'un objet, même incomplet ; la partie inventée d'une autre couleur | Remplacé | 4 | Proposition de la session de l'add-on, acceptée par le chirurgien (2026-12-29) ; journal, section R | à essayer |
| Aligner deux objets par paires de points (3 au moins), avec ou sans la taille, sur une copie ; partie à garder délimitée par une ligne (laisser le socle) | Identique | 4 | Demande du chirurgien (2026-12-30) ; add-on Object Creator Modificator 0.3.1, `swap.py` et `core.py` ; journal, section T | à essayer |
| Remplacer une partie d'un objet par un autre : ligne d'arrêt, raccord lisse, le reste identique triangle pour triangle | Identique | 4 | Même demande ; parité mesurée dans `essais/parite_swap` ; journal, section T | à essayer |
| S : agrandir ou étirer à la main, comme dans Blender (X, Y, Z ; chiffres ; Ctrl par crans) ; « Mode création » seulement, jamais sur l'anatomie | Identique | 4 | Geste de Blender ; journal, section T | à essayer |
| Carte d'épaisseur : la pièce se colore là où elle est trop mince, à l'échelle d'impression ; affichage seulement, refusée sur une pièce ouverte | Simplifié | 4 | Demande du chirurgien transmise par la session de l'add-on (2026-12-30) ; départ 1,0 mm (décidé par lui, 2026-12-30), ajustable dans le panneau | à essayer |
| Paroi d'orbite : surface continue lue sur le scan, là où l'os segmenté est percé ; ce qui est deviné n'est jamais montré comme lu | Remplacé | 4 | Demande du chirurgien transmise par la session de l'add-on (2026-12-30) ; méthode essayée sur une seule orbite : un essai dans `essais/` avant tout bouton. But à terme : les fractures (décidé par lui, 2026-12-30), donc comparer avec l'orbite saine en miroir et valider avant tout usage clinique | à planifier |
| Fenêtre des mouvements : se déplace, s'agrandit par un coin, garde sa place | Remplacé | 3 | Demande du chirurgien (2026-12-29) ; `table.rs` | à essayer |
| Chape | Identique | 4 | `splint.py` ; la génioplastie en a besoin | à essayer |
| Splint, trous de fils | Identique | 6 | `splint.py`, `splint_holes.py` | à essayer |
| Splint intermédiaire, allégement à l'ouverture | Identique | 6 | `intermediate.py`, `opening_relief.py` | à essayer |

## CBCT, IA et impression

| Élément | Sort | Étape | Source ou remarque | Statut |
|---|---|---|---|---|
| Lecture DICOM | Identique | 5 | `../omfs-planner/segmentation/dicom_input.py` | à essayer |
| Nouveau cas : champs préremplis, calculs en arrière-plan | Simplifié | 5 | `new_case.py` | à essayer ; bouton « Démarrer » pas vérifié |
| Trois coupes, fenêtre et niveau | Identique | 5 | `slice_core.py` à porter, `slice_viewer.py` à refaire | à essayer |
| Radiographies montrées ou cachées dans la vue 3D | Identique | 5 | Demande du chirurgien (2026-12-28) | à essayer |
| Segmentation IA, file d'attente | Simplifié | 5 | Absorbe Segmentator (Mac seulement) | à essayer |
| Segmentation remise à l'endroit, second passage sur les dents, contour calé sur l'image | Remplacé | 5 | Demande du chirurgien (2026-12-30) ; mesuré dans `essais/segmentation_dents` ; journal, section V | à essayer |
| Émail oublié signalé, ancienne segmentation à refaire signalée | Remplacé | 5 | Même demande | à essayer |
| Une dent à la fois, avec son numéro proposé, à partir de l'arcade segmentée | Remplacé | 5 | Même demande ; mesuré dans `essais/dents_une_a_une` ; journal, section W | à essayer |
| Canal mandibulaire : montrer où il est lu dans l'image et où l'IA le devine (3D, coupes, distance de la génioplastie) | Remplacé | après | `essais/canal_lu` ; journal X | à essayer |
| Version Windows, fabriquée depuis le Mac, un seul fichier à double-cliquer | Identique | 8 | Demande du chirurgien (2026-12-30) ; `distribution/windows.sh` ; journal, section Z | à essayer |
| Raccourcis écrits « Ctrl » sous Windows et « Cmd » sur Mac | Identique | 8 | Même demande ; `params::CMD` | à essayer |
| Mandibule du plan (même un STL) ajustée au CBCT : la sienne reste près des dents, ailleurs le bord de l'os du CBCT ; ses coupes sont refaites | Simplifié | 5 | `mandible_fusion.py`, `mandible_hu.py` | à essayer |
| Corrections de la segmentation, seuil HU | Identique | 5 | `volume_scene.py` | à essayer |
| Mandibule IA + Hounsfield | Identique | 5 | `mandible_fusion.py` | à essayer |
| Peau et voies aériennes par unités Hounsfield | Remplacé | 5 | Demande du chirurgien (2026-12-29) | à essayer |
| Peau et voies aériennes par IA | Écarté | 5 | `anatomy.py` ; retiré à la demande du chirurgien (2026-12-29) | écarté |
| IA sous Windows | Remplacé | 5 | Installateur actuel : Apple Silicon | à planifier |
| Plateau, supports, contrôles, .goo | Simplifié | 7 | `print_scene.py`, `print_chain.py`, `print_profiles.py` | à essayer |
| Installation et mises à jour | Remplacé | 8 | `installation.py` | à planifier ; voir plan.md, section 13 |

## Idées, rien de promis

| Élément | Sort | Étape | Source ou remarque | Statut |
|---|---|---|---|---|
| Alerte de vis trop proche d'une racine ou du nerf | Remplacé | après | `workflow.md` ; journal 4 | à planifier |
| Superposer les empreintes sans cliquer de paires | Remplacé | après | Journal 49 | à planifier |
| Module Implants | Remplacé | après | Demande du chirurgien (2026-12-28) ; journal 53 | à planifier |
