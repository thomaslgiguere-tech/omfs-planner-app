# Essai : les dents une à une, et un canal mandibulaire mieux suivi, en local (2026-12-30)

**Question** : à partir de la segmentation actuelle et du scan, sans nouveau modèle, peut-on donner à chaque dent son
propre volume, et un canal continu de chaque côté ?

Mêmes deux scans que `essais/segmentation_dents`, avec l'accord du chirurgien. Aucune de leurs données n'est ici.

## Critères, écrits avant le code

**Dents**
1. Autant de morceaux que de dents comptées à l'œil sur les coupes, pour les quatre arcades.
2. Aucune dent coupée en deux, aucune paire soudée.
3. La surface de l'arcade ne change pas : on partage un volume, on n'en retire rien.
4. Moins de 15 secondes de plus.

**Canal**
1. Un seul morceau de chaque côté, du foramen mandibulaire au foramen mentonnier, au seuil par défaut.
2. Il ne sort pas de la mandibule, sauf à ses deux bouts.
3. Là où le réseau était sûr, le milieu du canal ne bouge pas de plus de 0,5 mm.
4. Un bout ajouté là où le réseau ne voyait rien doit être annoncé comme deviné, jamais présenté comme lu.

Si un critère manque, rien n'entre dans l'application ; le résultat est noté quand même.

## Méthode retenue pour les dents

L'arcade est épaisse au milieu de chaque dent et mince entre deux voisines. On part des endroits les plus épais et on
s'étend jusqu'à rencontrer la dent d'à côté (`crates/kernel/src/basins.rs`). Deux bosses font deux dents si le passage
entre elles est plus mince d'au moins 0,5 mm. Aucun réseau, aucune dépendance de plus.

Les numéros sont proposés seulement s'il y a exactement dix dents entre les deux premières molaires, sans espace ouvert.
Sinon les dents sont comptées de droite à gauche, sans numéro.

## Résultats : dents

| | Dents comptées à l'œil | Trouvées | Numéros | Durée |
|---|---|---|---|---|
| CBCT, haut | 14 | 14 | 17 à 27 | 0,13 s |
| CBCT, bas | 14 | 14 | 47 à 37 | 0,13 s |
| Scanner, haut | 16 | 16 | 18 à 28 | 0,08 s |
| Scanner, bas | 16 | 16 | 48 à 38 | 0,14 s |

- Même résultat à tous les seuils essayés, de 20 à 70 %.
- Sur les coupes, aucune dent coupée en deux ni soudée, racines comprises (jugé à l'œil, quatre hauteurs par arcade).
- Surface de l'arcade : 95 % des points à moins de 0,006 mm, 99 % à moins de 0,14 mm. L'écart est au bord des contacts,
  arrondi par le lissage. Volume total : 0,4 % de moins au plus.

Les quatre critères sont remplis : c'est dans l'application.

## Résultats : canal

Un seul tube par côté, de 60 à 70 mm, au seuil par défaut, et son axe reste à 1,6 mm ou plus de la surface de l'os. Les
critères 1 et 2 sont donc déjà remplis depuis que le scan est remis à l'endroit : rien n'a été ajouté.

**Mais il n'est pas lu partout.** Sur le scanner, le canal est plus sombre que son pourtour sur presque toute sa longueur.
Sur le CBCT, dans la moitié avant (environ 20 mm avant le foramen mentonnier), le contraste est presque nul à plusieurs
endroits : la position y vient surtout de ce que le réseau a appris. Aucun tracé à la main ne permet de dire de combien il
se trompe.

## Limites

- Deux dentitions complètes, sans dent manquante, sans couronne métallique, sans appareil. Une prémolaire extraite et un
  espace ouvert n'ont été essayés que sur des dents inventées.
- Une dent en avant ou incluse peut fausser le compte. Une molaire avancée à la place d'une autre garderait un faux
  numéro : ils sont donc toujours « à vérifier ».
