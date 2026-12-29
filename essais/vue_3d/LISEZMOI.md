# Essai 1a : une fenêtre 3D en Rust, avec trois coupes (2026-12-28)

**Question** : une fenêtre egui + wgpu peut-elle être fluide sur un vrai cas et répondre à la main comme Blender ?

Code jetable. Il lit les cas, il ne les modifie jamais et n'en copie rien dans le dépôt.

## Critères, écrits avant le code

| # | Critère | Seuil |
|---|---|---|
| 1 | Rotation avec 1,5 million de triangles, fenêtre 4K | 60 images par seconde |
| 2 | Clic sur l'os : écart avec la vraie surface | 0,01 mm |
| 3 | Gestes du tableau de `docs/plan.md`, section 5 (sauf sculpture) | Tous présents |
| 4 | Trois coupes du CBCT avec le contour des maillages | Contour à un demi-voxel du bord ; changement de coupe sous 33 ms |
| 5 | Déplacer et tourner un objet par poignées, G, R, axes, chiffres | Valeur tapée exacte ; annuler redonne la position exacte |
| 6 | La main | Le chirurgien : « c'est naturel » |

## Résultat (Mac M5 Pro, écran 60 Hz)

| # | Mesure | Verdict |
|---|---|---|
| 1 | Fenêtre de 3600 x 1900 pixels, les quatre vues redessinées à chaque image : médiane 16,7 ms (60 images/s), pire 19,1 ms. Le dessin 3D seul prend 1,3 ms (médiane) | Réussi |
| 2 | Écart d'au plus 0,01 mm sur forme synthétique (test) | Réussi |
| 3 | Gestes rejoués par un script dans la vraie fenêtre, 26 vérifications sur 26. Le script envoie de faux événements : la main du chirurgien est au critère 6 | Réussi |
| 4 | Contour à moins d'un demi-voxel (test synthétique). Défilement des coupes : pire image 20,1 ms, contours compris, sur le vrai cas | Réussi |
| 5 | Valeur tapée exacte, annulation exacte | Réussi |
| 6 | « C'est naturel » | **Réussi** : le chirurgien, sur un vrai cas, le 2026-12-28 |

**Sur un vrai cas** (CBCT et 10 maillages, 5,4 millions de triangles visibles) : 60 images/s aussi, pire image 17,8 ms en
rotation. Lecture complète en 5,6 s, dont 3,9 s pour le CBCT. Les fichiers du cas n'ont pas été modifiés.
Mémoire : 2,9 Go avec le cas ouvert, à réduire dans l'application. Processeur au repos : 0 %.

**Pas essayé** : Windows, une carte graphique modeste, la sculpture (1c).

**À retenir pour l'application**
- Redessiner une vue seulement quand elle change.
- La police d'egui n'a pas les symboles de cadenas : les icônes se dessinent.
- Un point du viseur doit rester exactement sur sa coupe ; l'arrondi le faisait dériver sur un vrai volume.
- Le DICOM passe encore par le script Python de l'add-on, avec un fichier temporaire effacé après lecture.

## Lancer

`target/release/vue_3d` : formes synthétiques. Ajouter un dossier ou des fichiers pour ouvrir un cas, ou les glisser dans la fenêtre.
Vérifications : `cargo test` ; `--essai <dossier>` (gestes, avec captures d'écran) ; `--mesure` (fluidité) ; `--banc <dossier>`
(dessin seul). Avec un vrai cas, le dossier des captures doit être **hors du dépôt**.

# Essai 1c : les pinceaux de sculpture, dans la même fenêtre (2026-12-28)

**Question** : Lisser et Gonfler peuvent-ils suivre la main sur un gros maillage, avec la même main que Blender ?

## Critères, écrits avant le code des pinceaux

| # | Critère | Seuil |
|---|---|---|
| 1 | Coup de pinceau, du geste à l'image, pinceau de 10 mm sur 1,5 million de triangles | Moins de 33 ms, pire cas |
| 2 | Même effet que Blender 5.2.2, mêmes réglages de départ, sur un trait | 0,01 mm |
| 3 | Point entièrement masqué | Ne bouge pas du tout |
| 4 | Annuler un trait | Position exacte, moins de 33 ms |
| 5 | Anatomie d'origine | Jamais sculptée : on sculpte une copie |
| 6 | La main | Le chirurgien : « comme dans Blender » |

## Résultat 1c (Mac M5 Pro)

| # | Mesure | Verdict |
|---|---|---|
| 1 | 1,5 million de triangles, pinceau de 10 mm, du geste à l'image dessinée : médiane 4 ms, pire 12,5 ms. Dans la fenêtre, tracé rapide : 60 images/s, pire image 19 ms. Sur un vrai maxillaire de 3,6 millions de triangles : pire image 25 ms | Réussi |
| 2 | Contre de vrais traits de Blender 5.2.2 : Gonfler à 0,00001 mm, masque identique, Lisser à 0,007 mm au pire | Réussi |
| 3 | Aucun point masqué à 100 % ne bouge (test) | Réussi |
| 4 | Position exacte ; 2 à 9 ms | Réussi |
| 5 | « Copier pour sculpter » cache l'original et n'y touche pas ; le pinceau refuse un original | Réussi |
| 6 | « Comme dans Blender » | **Réussi** : le chirurgien, « ça marche très bien », le 2026-12-28 |

39 gestes rejoués par script sur 39, sur formes synthétiques et sur un vrai cas.

**Différences voulues ou connues avec Blender**
- Le tout premier point d'un trait de Lisser est plus fort dans Blender (il réutilise les positions de départ) : non copié.
- Ctrl + Lisser accentue les détails dans Blender ; ici, Ctrl ne change rien pour Lisser.
- La pression d'un stylet n'est pas lue.

**À retenir pour l'application**
- Seule la région touchée est calculée et envoyée à la carte graphique ; pas besoin de calculer sur la carte.
- Comme dans Blender, le pinceau agit dans une boule : sur une paroi mince, il touche aussi l'autre face. L'intrados doit
  donc être masqué à 100 % par l'application avant de sculpter un guide.
- Un masque peint à la main n'atteint pas tout à fait 100 % en un seul passage (99,9 % sur un long trait).
- Pas encore vérifié : si un trait crée une surface qui se croise elle-même. À contrôler avant l'export.

Comparer avec Blender : lancer `blender_pinceaux.py` (commande en tête du fichier), puis `vue_3d --pinceaux <dossier>`.

# Suite de 1c : voir ce que le pinceau touche (demande du chirurgien, 2026-12-28)

## Critères, écrits avant le code

| # | Critère | Seuil |
|---|---|---|
| 1 | Le rond épouse la surface et montre la zone touchée, plus foncée là où l'effet est fort | Ce qui est coloré = ce qui bouge |
| 2 | Zone « Surface » (comme l'Unwrap Brush de Meshmixer) : distance mesurée le long de la surface | Sur une plaque de 3 mm, l'autre face ne bouge pas du tout ; sur du plat, même résultat que la sphère à 2 % du rayon |
| 3 | Zone « Sphère » : inchangée | Toujours identique à Blender |
| 4 | Vitesse en zone Surface, pinceau de 10 mm, 1,5 million de triangles | Moins de 33 ms du geste à l'image |
| 5 | Maillage affichable d'une touche : arêtes, et sommets de près | 60 images/s sur le vrai cas |
| 6 | Shift + F : intensité, comme dans Blender | Valeur affichée ; Échap revient à l'ancienne |
| 7 | L'œil et la main | Le chirurgien |

## Résultats, 2026-12-28

| # | Mesure | Verdict |
|---|---|---|
| 1 | Zone dessinée avec la même distance que celle du pinceau ; vérifié par un test (zone Surface) et vu sur le vrai cas | Réussi |
| 2 | Plaque de 3 mm, pinceau de 6 mm de rayon : autre face immobile (0,000 mm), alors que la sphère la déplace de plus de 0,1 mm ; sur du plat, écart sous 2 % | Réussi |
| 3 | 7 traits sur 7 identiques à Blender (Gonfler 0,00001 mm, Lisser 0,007 mm au pire) | Réussi |
| 4 | Pinceau de 10 mm : 7 ms au pire (1,5 million de triangles), 8 ms sur le vrai cas ; 20 mm : 25 ms au pire | Réussi |
| 5 | Image du vrai cas avec maillage : 4 ms, 6 ms au pire (budget de 16,7 ms à 60 images/s), calculé hors fenêtre | Réussi |
| 6 | Shift + F, clic pour garder, Échap pour revenir : rejoués dans la vraie fenêtre (44 gestes sur 44, formes synthétiques et vrai cas) | Réussi |
| 7 | L'œil et la main | **Réussi** : le chirurgien, « ça me convient », le 2026-12-28 |

À retenir pour l'application :
- Le maillage est dessiné par la carte graphique, sans mémoire de plus. Sur Metal, il faut `fwidthFine` : la dérivée ordinaire
  de la position dans le triangle y vaut zéro. Windows (DirectX 12) l'annonce aussi, mais rien n'y est testé.
- En zone Surface, un morceau détaché n'est jamais touché, même s'il est tout près. Sur un os criblé de trous, l'effet contourne les trous.
- Le rond de la zone Surface suit les triangles : il est un peu anguleux sur un maillage grossier.
