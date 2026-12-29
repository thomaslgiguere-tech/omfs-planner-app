# Registre : ce qui est à faire et comment

Une ligne par élément. **Sort** : Identique, Simplifié, Remplacé, Écarté (voir CLAUDE.md). Le sort est une proposition
tant que le statut n'est pas « décidé ». **Statuts** : à planifier → décidé → en cours → à essayer → fait.
**Étape** : numéro dans `plan.md`, détaillé en morceaux dans `construction.md`. **Source** : module de `../omfs-planner/extension/omfs_planner/`.

Au 2026-12-28, tout est « à planifier », sauf la navigation 3D, les poignées de déplacement et les booléens Manifold : « décidé ».

## Cadre de l'application

| Élément | Sort | Étape | Source ou remarque |
|---|---|---|---|
| Fenêtre, menus, panneaux | Remplacé | 1-2 | `ui.py`, `ortho_ui.py`, `volume_ui.py`, `print_ui.py` ; une étape à la fois |
| Navigation 3D | Identique | 1 | `view.py` ; tableau dans plan.md ; dans le doute, Blender |
| Vues cliniques (face, profils, sous-mentale, vertex) | Identique | 2 | `view.py` |
| Rôles, couleurs, cadenas, œil | Identique | 2 | `roles.py`, `locking.py` |
| Sélection et poignées de déplacement | Simplifié | 2 | `movement_gizmos.py` ; seules les poignées, G et R déplacent |
| Annuler, refaire | Identique | 2 | Aussi dans l'atelier et la sculpture |
| Serveur MCP local, désactivé par défaut : vue, état du cas, commandes annulables | Remplacé | 2 | Demande du chirurgien (2026-12-28) ; morceau 2.8 de `construction.md` ; remplace `blender-mcp` |
| Fichier de cas, sauvegarde automatique | Remplacé | 2 | Remplace le .blend |
| Export d'un cas depuis l'add-on | Remplacé | 2 | À coder côté add-on, avec accord |
| Import et export STL, OBJ, PLY | Identique | 2 | `mesh_io.py` ; coordonnées brutes |
| Dossier de STL segmentés, glisser-déposer, rôle selon le nom | Identique | 2 | `ops_import.py`, `scene_setup.py`, `roles.py` |
| Valeurs par défaut, au même endroit | Identique | 2 | `params.py` ; valeurs « à confirmer » affichées comme telles |
| Mesures point à point | Identique | 2 | `measure.py` |
| Coupe et analyse, contours, tranche | Identique | 2-3 | `section.py`, `section_contours.py` |
| Carte de distance, volume commun | Simplifié | 3 | `distance_map.py`, `analysis.py` |
| Capture d'image | Identique | 3 | `snapshot.py` |
| Outils utilisés rangés | Remplacé | 4 | `tidy.py` ; la recette les remplace |
| Éditeur de nodes, matériaux, rendu, animation | Écarté | - | |
| Mode Développeur | Écarté | - | Remplacé par un journal d'erreurs |

## Noyau géométrique

| Élément | Sort | Étape | Source ou remarque |
|---|---|---|---|
| Booléens, solveur Manifold | Identique | 1 | Essai réussi sur formes synthétiques, aussi depuis Rust |
| Au démarrage, faire quelques coupes de volume connu ; si une est fausse, bloquer les coupes et le dire | Remplacé | 2 | Essai 1d (2026-12-28) : a détecté une coupe fausse sous Windows |
| Fonction `remquo` à nous, à la place de celle de Windows | Remplacé | 2 | `essais/vue_3d/src/remquo.rs` ; sans elle, les cylindres sortent tordus sous Windows ARM |
| Booléens sur maillage ouvert (Exact) | Remplacé | 1 | `osteotomy.py`, `ortho_osteotomy.py`, `trim.py`, `text_labels.py`, `analysis.py`, `bony_segments.py` ; trois options dans plan.md |
| Booléens Exact : renfort entre deux points, pièce test | Remplacé | 1, 4, 7 | `pins.py` (pièce qui peut se croiser elle-même), `print_scene.py` |
| Rayons, point le plus proche | Identique | 1 | BVH de Blender |
| Épaisseur, dégagement, lissage, remesh | Identique | 4 | Modificateurs ; parité à définir pour chacun |
| Grilles de distance (OpenVDB) | Remplacé | 4-5 | À écrire ou à lier ; voir plan.md |
| Réduction de maillage | Identique | 5 | Modificateur Decimate |
| Vérification avant impression | Simplifié | 4 | Automatique plutôt qu'un bouton |

## Planification

| Élément | Sort | Étape | Source |
|---|---|---|---|
| Recalage des empreintes, position zéro | Identique | 3 | `registration.py` |
| Couronnes de l'empreinte sur les dents CBCT | Identique | 3 | `crown_fusion.py` |
| Repères céphalométriques | Identique | 3 | `landmarks.py`, `point_balls.py` |
| Repère clinique | Identique | 3 | `reference_frame.py` |
| Ostéotomie de génioplastie | Simplifié | 3 | `osteotomy.py`, `osteotomy_gizmos.py` |
| Mouvement du segment, 6 degrés | Identique | 3 | `movement.py` |
| Le guide de coupe suit le segment | Identique | 4 | `movement.py` |
| Vis bicorticales | Identique | 3 | `screws.py` |
| Tissus mous | Simplifié | 6 | `soft_tissue.py` |
| Le Fort I, BSSO | Identique | 6 | `ortho_osteotomy.py`, `ortho_movement.py` |
| Occlusion, ressorts, assise | Identique | 6 | `occlusion*.py` |
| Occlusion segmentaire, report sur l'os | Identique | 6 | `occlusion_segments.py`, `bony_segments.py` |
| Occlusion validée, mandibule qui suit le Le Fort | Identique | 6 | `occlusion_record.py`, `mandible_snap.py` |
| Rotation condylienne | Identique | 6 | `condyle.py` |
| Céphalométrie en direct, tableau dans la vue | Identique | 6 | `cephalometry.py`, `cephalometry_table.py` |

## Atelier

| Élément | Sort | Étape | Source |
|---|---|---|---|
| Peindre une zone, en faire une coque | Simplifié | 4 | `guide_workshop.py` |
| Bord de coupe du guide, lissage de l'extérieur seulement | Identique | 4 | `guide_workshop.py` |
| Sculpture : Smooth, Flatten, Clay Strips, Inflate, Grab, masque | Identique | 1, 4 | Ces pinceaux seulement |
| Zone du pinceau visible sur la surface ; choix Sphère (Blender) ou Surface (Meshmixer, ne traverse pas une paroi mince) | Remplacé | 1, 4 | Demande du chirurgien (2026-12-28) ; essai `vue_3d` |
| Intrados masqué à 100 % automatiquement avant de sculpter un guide | Identique | 4 | `guide_workshop.py` ; confirmé par le chirurgien (2026-12-28) |
| Contrôle qu'une surface sculptée ne se croise pas, avant l'export | Remplacé | 4 | Confirmé par le chirurgien (2026-12-28) ; `essais/os_ouverts/src/crossing.rs` |
| Montrer le maillage : arêtes et sommets, d'une touche | Simplifié | 2 | Demande du chirurgien (2026-12-28) ; essai `vue_3d` |
| Sélection de faces : pinceau, lasso, liée, par angle | Simplifié | 4 | Sans « mode Édition » |
| Effacer et combler, densifier, boucher | Identique | 4 | `trim.py` |
| Coupe plane | Identique | 4 | `trim.py` |
| Manchons, trous de fixation et d'irrigation | Identique | 4 | `sleeves.py` |
| Pins, bras, renforts | Identique | 4 | `pins.py` |
| Méga Boolean | Remplacé | 4 | La recette fait l'ordre toute seule |
| Texte gravé ou en relief | Identique | 4 | `text_labels.py` |
| Base de modèle | Identique | 4 | `model_base.py` |
| Contrôle de l'occlusion avec le STL « bite » | Identique | 4 | `model_base.py` |
| Fusion dents + os | Identique | 4 | `tooth_bone.py` |
| Cylindres ajustables | Identique | 4 | `cylinders.py` |
| Chape | Identique | 4 | `splint.py` ; la génioplastie en a besoin |
| Splint, trous de fils | Identique | 6 | `splint.py`, `splint_holes.py` |
| Splint intermédiaire, allégement à l'ouverture | Identique | 6 | `intermediate.py`, `opening_relief.py` |

## CBCT, IA et impression

| Élément | Sort | Étape | Source ou remarque |
|---|---|---|---|
| Lecture DICOM | Identique | 5 | `../omfs-planner/segmentation/dicom_input.py` |
| Nouveau cas : champs préremplis, calculs en arrière-plan | Simplifié | 5 | `new_case.py` |
| Trois coupes, fenêtre et niveau | Identique | 5 | `slice_core.py` à porter, `slice_viewer.py` à refaire |
| Segmentation IA, file d'attente | Simplifié | 5 | Absorbe Segmentator (Mac seulement) |
| Corrections de la segmentation, seuil HU | Identique | 5 | `volume_scene.py` |
| Mandibule IA + Hounsfield | Identique | 5 | `mandible_fusion.py` |
| Repères, peau et voies aériennes IA | Identique | 5 | `landmarks_ai.py`, `anatomy.py` |
| IA sous Windows | Remplacé | 5 | Installateur actuel : Apple Silicon |
| Plateau, supports, contrôles, .goo | Simplifié | 7 | `print_scene.py`, `print_chain.py`, `print_profiles.py` |
| Installation et mises à jour | Remplacé | 8 | `installation.py` |
