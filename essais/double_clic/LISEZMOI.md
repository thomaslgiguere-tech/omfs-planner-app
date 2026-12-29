# Essai 1d : une application qui s'ouvre d'un double-clic

Question : le même code s'ouvre-t-il d'un double-clic sur Mac et sur Windows, sans rien installer ?

Le code est celui de `../vue_3d` (fenêtre, 3D, pinceaux), avec en plus le moteur de coupe Manifold, écrit en C++ : c'est la
pièce la plus délicate à porter. Au démarrage, l'application fait cinq petites coupes et vérifie les volumes.

## Critères, écrits avant le code

| # | Critère | Seuil |
|---|---|---|
| 1 | Mac : s'ouvre comme par un double-clic, sans le Terminal ni l'environnement de programmation | Fenêtre visible, contenu affiché |
| 2 | N'a besoin que de ce que macOS fournit | Aucune bibliothèque hors du système |
| 3 | Moteur de coupe présent et juste | Volume percé exact à 0,001 mm³ |
| 4 | Démarrage | Fenêtre affichée en moins de 2 s |
| 5 | Poids | Moins de 100 Mo |
| 6 | Windows : même code, s'ouvre dans la machine virtuelle | Fenêtre visible, coupe juste |
| 7 | Une carte graphique plus simple n'empêche pas l'ouverture | S'ouvre, avec moins d'affichage au besoin |

## Résultats, 2026-12-28 (MacBook M5 Pro)

| # | Mesure | Verdict |
|---|---|---|
| 1 | Lancée par macOS comme un double-clic, sans le Terminal ; 44 gestes sur 44 rejoués dans l'application | Réussi |
| 2 | Seulement des bibliothèques de macOS (13 ou plus récent annoncé ; essayé sur la version installée ici seulement) | Réussi |
| 3 | Bloc percé, volume juste à 0,001 mm³ près | Réussi |
| 4 | 1,2 s la première fois, 0,5 s ensuite, objets synthétiques affichés (1,5 million de triangles) | Réussi |
| 5 | 12 Mo ; 535 Mo de mémoire avec les objets synthétiques | Réussi |
| 6 | Fichier .exe unique de 26 Mo ; s'ouvre d'un double-clic dans Windows 11 ARM ; vues, copie et pinceau marchent, 40 à 60 images/s. Coupe fausse au premier essai ; corrigée, les cinq coupes de contrôle sont justes à 0,001 mm³ près | Réussi dans la machine virtuelle ; **vrai PC pas essayé** |
| 7 | Mode simple : s'ouvre sans l'affichage du maillage, sur Mac (imposé) et dans la machine virtuelle (carte simulée, OpenGL) | Réussi |

À retenir :
- **Sur un autre Mac**, l'application sera bloquée à la première ouverture : elle n'a qu'une signature locale. Il faudra le
  compte développeur Apple (étape 8).
- Elle est faite pour les Mac Apple Silicon. Un Mac Intel demanderait une deuxième version, pas essayée.
- **Affichage du maillage sous Windows** : il demande le compilateur DXC de Microsoft, à livrer avec l'application. Sans lui,
  l'application s'ouvre quand même (mode simple).
- La machine virtuelle est un Windows 11 ARM : elle fait tourner la version x86-64 par traduction, donc sa vitesse ne dira rien.

- **Sous Windows aussi**, un programme sans signature déclenche un avertissement au téléchargement (vu dans Edge). À prévoir
  avec la signature, étape 8.
- Sous Windows, le programme écrit `rapport.txt` à côté de lui : heure de départ, moteur de coupe, carte graphique, erreurs.
- **Coupe fausse sous Windows, cause trouvée** : Manifold calcule ses sinus avec `remquo`, une fonction fournie par Windows. Dans
  la machine virtuelle, elle ne remplit pas le quotient quand l'angle est 0 : les cylindres sortaient tordus (volume du bloc
  percé 3692,705 au lieu de 3717,711 mm³). Mesuré directement : la fonction laisse la valeur mise d'avance.
- **Correction** : notre propre `remquo` (`../vue_3d/src/remquo.rs`) remplace celle de Windows. Elle donne exactement la même
  réponse que celle du Mac sur 2 millions de valeurs. À reprendre dans l'application, avec le contrôle au démarrage.
- On ne sait pas si un PC ordinaire a le même défaut. Avec la correction, l'application ne dépend plus de cette fonction.

Pour refaire l'application : `essais/double_clic/mac.sh` et `windows.sh` (demandent Rust et cmake ; mingw-w64 pour Windows). Elle sort dans `essais/double_clic/dist/`.
