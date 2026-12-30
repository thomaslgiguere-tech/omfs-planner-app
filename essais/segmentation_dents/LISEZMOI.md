# Essai : une segmentation des dents plus fidèle, en local (2026-12-30)

**Question** : peut-on obtenir des dents, une mandibule et un maxillaire plus justes que ceux du programme actuel, sans
nouveau modèle, sans rien télécharger et sans rien envoyer hors de l'ordinateur ?

Deux scans, avec l'accord du chirurgien : un CBCT anonymisé (voxels de 0,30 mm, coupes axiales) et un scanner (0,36 mm,
coupes sagittales de 0,6 mm). Aucune donnée de ces scans n'est dans ce dépôt.

## Comment juger

- **Couronnes, CBCT seulement** : les scans optiques des arcades servent de vérité. Ils sont recalés sur les dents, puis
  affinés sur l'image seule. Mesure : distance entre la surface dessinée et le scan optique.
- **Émail oublié, les deux scans** : le volume plus dense que tout os, près des dents, donné à aucune dent. Pas besoin
  de référence.
- **Racines, os, canal** : aucune vérité ici. Seulement l'œil sur les coupes et le nombre de morceaux.

## Ce qui n'allait pas

1. **Coupes couchées** : le réseau (nnU-Net) ne regarde pas la direction des coupes et a appris sur des coupes axiales.
   Le scanner, enregistré en coupes sagittales, lui était donné tel quel, donc couché. C'est la cause des plus grosses
   erreurs.
2. **Grille du réseau** : il travaille à 0,31 × 0,45 × 0,45 mm, plus gros que le CBCT.
3. **Contacts** : les dents voisines sont soudées.

## Résultats

Scanner à coupes sagittales, même réseau :

| | Avant | Remis à l'endroit |
|---|---|---|
| Émail oublié | 200 mm³ | 4 mm³ |
| Incisives du bas | un secteur perdu ou donné à la mandibule | présentes, racines comprises |
| Mandibule | 3 morceaux, un manque dans la branche montante, l'os hyoïde compté dedans | 1 morceau |
| Canal | 4 morceaux | 2, un par côté |

CBCT, surface telle que l'application la dessine (40 %, lissage 10), faces libres des couronnes :

| | Haut avant | Haut après | Bas avant | Bas après |
|---|---|---|---|---|
| Écart médian | 0,13 mm | 0,11 mm | 0,13 mm | 0,12 mm |
| 9 points sur 10 à moins de | 0,37 mm | 0,28 mm | 0,36 mm | 0,28 mm |
| À plus de 0,5 mm | 3,8 % | 1,9 % | 4,1 % | 1,7 % |
| Aux contacts entre dents, à plus de 0,5 mm | 71 % | 58 % | 56 % | 43 % |

Essayé et écarté :
- Les 8 vues en miroir de l'ancien mode « précis » : aucun gain mesurable sur les dents, 4 fois plus long.
- Agrandir de 1,8 fois : les bords incisifs disparaissent (46 mm³ d'émail oublié). 1,2 est le meilleur compromis.

**Contre le mode rapide**, celui que le chirurgien utilise : refait sur la région des dents, il donne les mêmes chiffres que
la colonne « Avant » (couronnes du CBCT à plus de 0,5 mm : 2,3 et 3,0 %, contre 2,4 et 3,1 % pour le fichier de départ,
avant lissage ; émail oublié du scanner : 203 mm³). Le mode rapide n'a pas été refait sur la tête entière.

Durée : 134 s et 197 s (dont une cinquantaine à lire la clé USB). L'ancien mode rapide était annoncé à 3 à 5 min.

## Limites

- **Deux scans ne prouvent rien en général.** Les réglages ont été choisis sur ces deux-là.
- Le recalage du scan optique s'appuie sur la même image : l'écart médian de 0,11 mm contient sa propre erreur.
- Les contacts restent soudés à environ un endroit sur deux : le scan lui-même n'y montre souvent aucun espace.
- Les racines ne sont pas mesurées. Le bord d'une racine dans l'os reste celui du réseau.
- Le canal n'a pas été comparé à un tracé fait à la main.

## Pour aller plus loin

- Suite : `essais/dents_une_a_une` (chaque dent séparée, sans nouveau modèle ; canal mesuré).
- Une dent à la fois, avec son numéro : TotalSegmentator a publié un modèle « teeth » (dents, pulpes, canaux). Son code est
  libre, mais ses images d'apprentissage (ToothFairy3) sont réservées à un usage non commercial. À télécharger seulement
  avec l'accord du chirurgien, et à comparer avec les mêmes mesures.
- Améliorer vraiment le réseau demande des dizaines de cas corrigés à la main. Chaque cas corrigé dans l'application
  pourrait en devenir un, gardé sur l'ordinateur.

## Refaire

`ia/segmenter.py` fait la segmentation, `ia/essai_segmenter.py` la vérifie sur une dent inventée.
