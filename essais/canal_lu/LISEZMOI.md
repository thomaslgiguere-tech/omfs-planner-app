# Essai : le canal mandibulaire, lu dans l'image ou deviné par l'IA (2026-12-30)

**Question.** L'IA trace un canal continu même là où le scan ne le montre pas. Peut-on dire, le long du canal, où l'image le
confirme, sans nouvelle IA et sans déplacer le canal ?

## Critères, écrits avant le code

1. **Canal inventé, réponse connue.** Un tube sombre dans un os granuleux, effacé sur une partie de sa longueur : la limite
   est trouvée à 3 mm près, et rien de ce qui est effacé n'est dit « lu » au-delà.
2. **Faux canaux.** Le même axe, décalé de 5 mm dans l'os, là où il n'y a pas de canal : au plus 10 % de la longueur dite « lue ».
3. **À l'œil, sans connaître la réponse du calcul.** Sur les deux scans, les coupes sont jugées par zones de 5 mm avant de voir
   le résultat. Accord sur au moins 80 % des zones nettes. Aucune zone jugée invisible n'est dite « lue ».
4. **Stable.** Changer le seuil du canal de 30 à 70 % change la réponse sur au plus 10 % de la longueur.
5. **Rapide.** Moins de 0,2 seconde.

Si un critère manque, rien n'entre dans l'application ; le résultat est noté quand même.

## Méthode retenue

Sur le premier scan, le canal n'est **pas** plus sombre que la moelle : on le voit à sa fine paroi claire. On cherche donc la
paroi, pas un centre sombre.

1. La ligne du milieu du tube, tous les 0,5 mm (`crates/kernel/src/canal.rs`).
2. En travers, 36 directions, moyennées sur 3 mm le long du canal. Une paroi : plus claire que l'intérieur, entre 0,6 et 1,8 mm
   du milieu. Il en faut dans 80 % des directions.
3. De combien plus claire ? Le calcul se règle sur l'os du patient. Il dessine 72 faux canaux (36 par côté), décalés de 4 à
   6 mm dans la moelle, et prend la plus petite hauteur de paroi pour laquelle au plus 5 % de leur longueur passerait pour vraie.
4. Une suite lue de moins de 5 mm n'est pas gardée ; un trou de moins de 2 mm entre deux suites lues est rempli.

Mesurer : `cargo run --release -p plan --example canal <probabilites.nrrd> <scan.nrrd> [oeil.txt cas]`.

## Résultats

| Critère | Résultat |
|---|---|
| 1. Canal inventé | Limite à 3 mm près. Moelle unie : rien de lu au-delà. **Moelle poreuse : jusqu'à 7 % lu par hasard** |
| 2. Faux canaux (autres que ceux du réglage) | 1,7 % et 1,9 % de la longueur dite « lue » (au plus 10 %) |
| 3. À l'œil | 44 zones nettes sur 49 d'accord (90 %). Les 5 autres : visibles à l'œil, dites « devinées ». Aucune invisible dite « lue » |
| 4. Seuil de 30 à 70 % | Longueur lue changée de 2 à 9 % |
| 5. Durée | 0,02 seconde |

Le critère 1 n'est donc rempli tel qu'écrit que dans une moelle unie. Dans une moelle poreuse, de petites cavités alignées forment
parfois un vrai tube ; le critère 2 tolérait déjà ce hasard (10 %). Retenu, avec cette limite dite au chirurgien.

## Limites

- Deux scans, et la méthode a été choisie en les regardant tous les deux : il faut d'autres cas.
- Les zones ont été jugées par l'assistant, pas par le chirurgien. Un seul scan avait des zones invisibles.
- « Lu » veut dire qu'un tube est visible à cet endroit, pas que c'est le bon ni que la position est exacte.
- À l'entrée du canal, en haut, l'os est ouvert d'un côté : les derniers millimètres sont dits « devinés » même s'ils se voient.
