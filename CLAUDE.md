# Application indépendante OMFS Planner

Phase 2 d'OMFS Planner : une application autonome de planification chirurgicale virtuelle et de conception de guides
imprimés, en chirurgie maxillo-faciale. On double-clique, on est dans l'application. Mac d'abord, Windows ensuite.
Ce n'est **ni un clone de Blender, ni Blender avec l'add-on**.

**État (2026-12-30, 0.3.1) : version préliminaire, à essayer par le chirurgien.** Les étapes 1 à 7 sont construites sur Mac ; ce qui
reste à vérifier est dans `docs/journal.md`. La version Windows se fabrique sur le Mac (`distribution/windows.sh`) et a été essayée en machine virtuelle ; un vrai PC reste à faire. Dépôt public :
`github.com/thomaslgiguere-tech/omfs-planner-app`, branche `main` ; tout ce qui est poussé est visible de tous.

**Pile** : Rust, egui (fenêtre), wgpu (3D), Manifold (booléens). L'IA reste un programme Python séparé. Licence GPL 3 ou ultérieure.

## Documents

| Document | Rôle |
|---|---|
| `CLAUDE.md` | La méthode : comment on décide, les règles |
| `docs/plan.md` | Où on va : architecture, étapes, décisions prises |
| `docs/construction.md` | Dans quel ordre on bâtit : chaque morceau, sa source et sa preuve |
| `docs/registre.md` | Tout ce qui est à faire, une ligne par élément, avec son statut |
| `essais/` | Preuves de concept, chacune avec sa question et son résultat |

## Le projet de référence

`../omfs-planner` (add-on Blender 5.2.2) est la **référence de comportement**. On le lit, on ne le modifie pas d'ici.
- Contenu clinique : `../omfs-planner/docs/workflow.md` gagne toujours.
- Valeurs par défaut : `../omfs-planner/extension/omfs_planner/params.py`.
- Gestes et outils : le module concerné, et `guide_workshop.py` pour l'atelier.
- L'add-on reste l'outil utilisé pour les vrais cas tant que l'application n'a pas prouvé qu'elle fait pareil.

## Méthode : comment décider

Pour chaque fonction, geste ou écran, dans l'ordre :

1. **Est-ce que le déroulement actuel s'en sert ?** Chercher dans `workflow.md` et le code de l'add-on. Sinon : non.
2. **Quel geste clinique ça sert ?** Le nommer sans vocabulaire Blender (« couper l'os », pas « modificateur Boolean »).
3. **Quel sort ?** Un seul parmi :
   - **Identique** : le résultat ou le réflexe de la main doit être le même (navigation, booléens, mesures).
   - **Simplifié** : même résultat, moins d'étapes ou de réglages visibles. C'est le choix par défaut.
   - **Remplacé** : Blender l'imposait, une meilleure façon existe.
   - **Écarté** : Blender l'offre, le chirurgien ne s'en sert pas.
4. **Comment on prouve que c'est bon ?** Écrire la vérification avant le code.

### Dans le doute

**Geste, raccourci, navigation : faire comme dans Blender** (décidé par le chirurgien). Pour le reste :
Regarder comment le déroulement actuel fait, le prendre comme règle provisoire, et inscrire la ligne dans
`docs/registre.md` avec le statut « à planifier ». Continuer sans bloquer. Ne poser une question au chirurgien que si
la réponse change la clinique, la sécurité, ou est coûteuse à défaire ; regrouper ces questions, avec une
recommandation pour chacune.

### Ajouter par incréments

- Rien n'entre dans l'application sans sa ligne au registre.
- Un incrément = une chose que le chirurgien peut essayer de bout en bout. Il l'essaie avant le suivant.
- Un risque technique se règle par un petit essai avec un critère de réussite écrit d'avance, pas par un débat.
- Un nouveau bouton doit mériter sa place : d'abord voir si un bouton existant peut faire le travail.

## Règles d'architecture

- **Rapide et léger** : c'est la raison du choix de Rust. Mesurer démarrage, mémoire, poids et fluidité à chaque étape ; pas
  de dépendance pour ce qui s'écrit en quelques dizaines de lignes.
- **Un calcul porté de l'add-on se vérifie contre l'add-on** : mêmes entrées synthétiques, mêmes chiffres, tolérance écrite dans le test.
- Le noyau s'utilise aussi en ligne de commande, pour les tests et les longs calculs.
- **Le noyau ne connaît pas l'interface.** Géométrie, plan chirurgical et calculs fonctionnent sans fenêtre et se
  testent seuls. L'interface appelle le noyau, jamais l'inverse.
- **Concepts génériques** : segments, plans, mouvements, guides. La génioplastie, le Le Fort et la BSSO sont des préréglages.
- **Un seul point d'entrée par opération géométrique** (une fonction pour tous les booléens, une pour les rayons, etc.),
  pour pouvoir changer de moteur sans toucher aux outils.
- **Recette, pas résultat** : le plan garde les étapes (os + coupe + mouvement) et recalcule. L'original reste intact.
- Toute action passe par une commande annulable (Cmd+Z / Ctrl+Z), sans exception.
- Toutes les valeurs par défaut au même endroit, avec leur unité.
- Rien de propre au Mac dans le noyau : chemins, processus et raccourcis passent par une couche système.
- Un calcul long ne gèle jamais la fenêtre : arrière-plan, progression, annulation.

## Règles de géométrie

- 1 unité = 1 mm. Coordonnées du patient LPS : +X gauche, +Y postérieur, +Z supérieur.
- L'anatomie n'est jamais réorientée ; le repère clinique est un objet à part. L'export sort en coordonnées d'origine.
- Les données du CBCT ne sont jamais modifiées. Les exceptions décidées par le chirurgien sont dans le CLAUDE.md de l'add-on.
- Calculs en double précision ; simple précision pour l'affichage et les fichiers STL.

### Booléens : identiques à Blender

- La référence est Blender **5.2.2**, le même solveur que l'outil actuel (Manifold presque partout, Exact en repli).
- « Identique » veut dire : même surface à 0,001 mm près, même volume, même état fermé ou ouvert. Le découpage en
  triangles peut différer.
- Le solveur Manifold de Blender **ne fait rien** sur un maillage ouvert (simple avertissement). Ici, une opération qui
  échoue le dit toujours à l'écran.
- Chaque booléen vérifie son résultat : fermé, volume plausible, nombre de pièces.
- Mettre à jour le moteur booléen exige de repasser toute la suite de parité.

## Sécurité

- **Jamais de données de patients dans git**, ni nom, initiales ou capture d'un vrai cas, dans le code, les tests ou les documents.
  Tests sur maillages synthétiques.
- Rien ne quitte l'ordinateur : pas de télémétrie, pas de service en ligne pour les cas.
- Outil de recherche et d'enseignement, pas un dispositif homologué ; le chirurgien vérifie chaque plan et chaque guide.
- Avant d'ajouter une dépendance : licence, Mac et Windows, poids. L'inscrire dans `docs/plan.md`.
- Demander avant toute action destructrice. Publier ou pousser seulement sur demande.

## Travailler avec le chirurgien

- Il est chirurgien, pas programmeur. Expliquer en français simple, en partant du geste.
- Il veut déléguer : décider ce qui est réversible, le noter, avancer.
- Interface et documents en français ; code et commentaires en anglais, comme dans l'add-on.
- Une fonction par commit.
