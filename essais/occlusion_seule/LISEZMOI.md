# Deux empreintes seules : traits entre les dents et assise de l'occlusion

Question : avec deux empreintes et rien d'autre (ni CBCT, ni superposition), est-ce que l'application trouve les contacts entre
les dents, et assoit l'arcade du haut dans une occlusion utilisable ?

Point de départ, le 2026-12-30 : le chirurgien juge les traits proposés « terribles, juste la moitié sont corrects », et l'assise
inutilisable. Mesuré sur ses deux arcades : 17 traits en haut pour 12 contacts, 9 en bas pour 13. L'assise bascule quand les
ressorts sont peu étalés ; celle de Blender bascule aussi, plus souvent.

## Critères, écrits avant le code

Matériel : quatre arcades (51 contacts). Deux sont exportées en occlusion : leur place d'origine sert de vérité.

1. **Traits :** au moins 95 % des contacts à moins de 1,5 mm ; au plus un trait faux par arcade.
2. **Jamais basculée :** aucun essai, quels que soient les clics, ne finit à plus de 5 mm de la vérité.
3. **Près de la vérité :** clics à 1 mm près, erreur médiane sous 1 mm aux incisives et aux molaires.
4. **Contacts :** plus de surface de contact que l'assise actuelle en moyenne, et du contact à droite, à l'avant et à gauche.
5. **Incisives :** surplomb horizontal et vertical positifs à chaque essai, et affichés en millimètres.
6. **Limites de chevauchement** respectées (0 mm à l'avant, 0,2 mm à l'arrière, à 0,05 mm près).
7. **Durée :** moins de 5 secondes.

## Pourquoi ça allait mal

- **Traits :** sans superposition sur le CBCT, tout le scan (gencive et palais compris) comptait comme des couronnes.
- **Assise :** les ressorts décidaient aussi de la bascule. Deux canines et la ligne médiane sont presque sur une même ligne :
  l'arcade tournait autour. De plus, la gencive attirait autant que les dents, et une seule place était essayée.

## Ce qui a changé

- **La rangée de dents est lue sur l'empreinte** (`crates/plan/src/row.rs`) : plan des dents, avant de l'arcade, bords et
  cuspides, puis l'endroit le plus étroit entre deux dents. Les traits de l'occlusion et de « Modèle imprimé » s'en servent.
- **L'assise part à plat, dents contre dents.** Les ressorts ne donnent que la place et l'orientation vue de dessus. 27 départs
  voisins sont essayés, et la meilleure place est gardée : le plus de contact, réparti à droite, à l'avant et à gauche, avec un
  surplomb positif et des ressorts courts.
- Si les dents ne sont pas reconnues, l'ancienne méthode sert encore, avec trois ressorts.

## Résultats, le 2026-12-30

Essais : `cargo run --release -p plan --example traits` et `--example assise`. Les empreintes ne sont pas dans le dépôt.

| Critère | Avant | Maintenant | Verdict |
|---|---|---|---|
| 1. Traits, occlusion (deux arcades de référence, 25 contacts) | 19 trouvés, 7 faux | 25 trouvés, 0 faux, 1,2 mm au plus | réussi |
| 1. Traits, « Modèle imprimé » (mêmes arcades) | 19 trouvés, 5 faux | 25 trouvés, 0 faux | réussi |
| 2. Jamais basculée (14 essais) | bascule avec 3 ressorts | 2,6 mm au plus | réussi |
| 3. Clics à 1 mm : incisives et molaires | | médiane 0,5 mm aux incisives, 0,6 mm à la 16, 1,2 mm à la 26 | **manqué à la 26** |
| 4. Contact moyen | 24 mm² | 30 mm², toujours à droite, à l'avant et à gauche | réussi |
| 5. Surplomb horizontal et vertical | non mesurés | 1,9 à 2,7 mm et 1,5 à 3,4 mm (vérité : 2,2 et 2,8) | réussi |
| 6. Chevauchement | | 0,03 mm au plus à l'avant, 0,23 mm à l'arrière | réussi |
| 7. Durée | | 2 à 3 secondes | réussi |

L'add-on Blender, avec les mêmes clics, bascule dans 7 essais sur 13.

Les deux autres arcades (26 contacts) donnent 13 traits chacune, justes à l'œil, et s'assoient avec deux ressorts : surplomb de
1,6 et 1,0 mm, contact des trois côtés. Leur vraie occlusion n'est pas connue.

## Limites

- Quatre arcades seulement, et les réglages ont été choisis sur elles. Aucune n'a de dent absente ni d'appareil complet ; une dent
  absente n'est essayée que sur une arcade inventée.
- Les contacts de référence ont été pointés par l'assistant, pas par le chirurgien.
- L'occlusion d'origine sert de vérité, mais la place trouvée a plus de contact qu'elle : elle peut donc en différer sans être fausse.
- Un ressort cliqué à 2 mm de sa place peut encore laisser 2 à 3 mm d'écart aux molaires.
- Un surplomb recherché positif : une vraie classe III ou un bout à bout voulu demande « Ajuster le haut », puis « Reprendre d'ici ».
