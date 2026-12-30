# Journal : à vérifier ensemble

Construit seul dans la nuit du 28 au 29 décembre 2026. Réponds par numéro, en quelques mots : « 4 ok », « 12 plutôt comme ça », « 20 non ».
Tout ce qui n'est pas commenté reste comme c'est.

## A. Questions qui attendent ta réponse

- [ ] **1. Os mal fermés** : je propose « toujours fermé, avec les bouchons affichés » au lieu de « même état que Blender ». L'application fait déjà ainsi ; la règle de `CLAUDE.md` n'est pas changée.
- [ ] **2. Marges à faire valider par un superviseur** : 4 mm du nerf, 3 mm des racines, 0,5 mm d'erreur de superposition. Aussi les ratios des tissus mous, tirés de l'add-on.
- [ ] **3. Cas de travail** : le champ du nom contient un nom de remplacement. Les champs du dossier et de la naissance sont remplis : sont-ils réels ?
- [ ] **4. Vis trop proche d'une racine ou du nerf** : pas d'alerte pour l'instant, comme dans l'add-on. Je recommande de l'ajouter en premier.
- [x] **5. État dans `CLAUDE.md`** : mis à jour le 2026-12-29, à la publication.
- [x] **6. Mises à jour par Git** : publié le 2026-12-29 (dépôt `omfs-planner-app`). Mettre à jour = relancer la ligne d'installation. La fabrication automatique par GitHub reste à faire.

## B. À essayer en premier

- [ ] **7.** Glisser le dossier du cas dans la fenêtre : tout s'importe, les noms passent en français, peau, voies aériennes et vertèbres restent cachées.
- [ ] **8.** « Radiographies en 3D » et « Repères » en haut à droite ; « Modules » cache les groupes de panneaux dont tu ne te sers pas.
- [ ] **9.** Une génioplastie, puis son guide, du trait jusqu'à l'export.
- [ ] **10.** Un Le Fort, l'occlusion, puis les deux splints.

## C. Affichage : est-ce assez dégagé ?

- [ ] **11.** Seul le panneau en cours montre ses poignées, points et tableaux. Les autres panneaux ouverts ne montrent rien.
- [ ] **12.** Les poignées d'un objet sont cachées par défaut ; G et R marchent toujours. Bouton « Poignées » pour les voir.
- [ ] **13.** Une fois l'occlusion validée : ressorts, carte, fantôme et empreintes quittent la vue. Pareil pour les points d'un splint terminé.
- [ ] **14.** Un clic traverse les objets verrouillés ; un clic à côté (8 pixels ou moins) prend la surface voisine.
- [ ] **15.** Pendant les arrêts de la BSSO, la vue passe de profil et la mandibule se cache. Trop brusque ?
- [x] **16.** Le tableau du mouvement couvrait le bas à droite de la vue : il se déplace et change de taille depuis le 2026-12-29 (points 113 et 114).
- [ ] **17.** Le ressort central s'appelle « Midline », comme dans l'add-on. Le traduire ?

## D. Différences voulues avec l'add-on

- [ ] **18.** Pas de bouton Méga Boolean : la pièce se refait dès que tu lâches la souris. Les trous gagnent toujours.
- [ ] **19.** Manchons, bord de coupe et butées des pins suivent la vis ou le trait tout seuls.
- [ ] **20.** L'intrados est protégé à 100 % dès qu'on sculpte un guide ou un splint. Changer l'épaisseur après la sculpture oblige à « Revenir à la coque ».
- [ ] **21.** « Modifier une zone » (en violet) remplace la sélection de faces du mode Édition.
- [ ] **22.** Un renfort qui dépasserait le bord de la pièce est refusé, avec la raison.
- [ ] **23.** Occlusion : pas de copie de l'arcade. L'empreinte du haut bouge elle-même, sa place d'origine est gardée. Après le report sur l'os, seules les dents du CBCT suivent les segments.
- [ ] **24.** Le Fort segmentaire sans dents du CBCT : 3 traits de plus sont proposés derrière les dernières molaires ; retire-les au besoin.
- [ ] **25.** Le bloc du splint ne se replie plus sur lui-même dans une arcade serrée, contrairement à l'add-on. Il peut rester un petit pli du côté de la langue.
- [ ] **26.** Splint : la marge de 0,9 mm par défaut est trop mince pour des trous de fils de 1,5 mm ou un texte gravé de 0,5 mm. Environ 3,5 mm règle les deux. Changer la valeur par défaut ?
- [ ] **27.** Tissus mous : une « Peau prédite » suit les segments ; celle du patient ne change jamais.
- [ ] **28.** Impression : les pièces du plateau suivent le plan sans bouton ; une empreinte brute est refusée, c'est son modèle qui s'imprime.
- [ ] **29.** Une structure cachée au moment de « Valider » la segmentation n'est pas gardée, comme dans l'add-on.
- [ ] **30.** Texte : police de l'application, pas celle de Blender.
- [ ] **31.** Fermer (Cmd+Q aussi) demande s'il faut enregistrer. Une copie du travail se fait toutes les 2 minutes et se propose après une panne. Elle reste sur cet ordinateur et s'efface une fois le cas enregistré. En échange, Cmd+H (masquer) ne marche plus.

## E. Limites connues

- [ ] **32.** Modèles dentaires : la vérification peut dire « À corriger » pour quelques triangles qui se croisent. Sur le cas d'essai : 2 en haut, venus de l'empreinte ; 32 en bas, dont 14 de l'empreinte et 18 de plis minuscules du socle.
- [ ] **33.** Une coque posée sur des alvéoles ou un foramen peut se croiser : « Refaire le maillage ».
- [ ] **34.** Assise de l'occlusion : 0,3 à 0,7 mm d'écart avec l'add-on quand il n'y a que 3 ressorts, car l'add-on tire ses points au hasard.
- [ ] **35.** Supports d'impression : environ 4 % de moins que l'add-on.
- [ ] **36.** Séparer le Le Fort prend 9 s, la BSSO 3,4 s, en arrière-plan. Mémoire avec le vrai cas : 1,9 à 2,4 Go.
- [ ] **37.** Ouvrir une segmentation alors que des os STL sont déjà là superpose les deux.
- [ ] **38.** Double-cliquer un fichier `.omfs` dans le Finder n'ouvre pas encore l'application : passe par « Ouvrir » ou glisse-le.
- [ ] **39.** Manque par rapport à l'add-on : le cylindre libre ajustable (manchons et trous le sont), la simplification de maillage, l'export d'un cas `.blend`.

## F. Pas encore vérifié

- [ ] **40.** Les fenêtres « Choisir un fichier » et « Enregistrer sous » du Mac : je ne peux pas les cliquer moi-même.
- [ ] **41.** Lancer l'IA depuis le bouton « Démarrer » : le programme a été appelé, pas ce bouton.
- [ ] **42.** Contrôle du bite avec un vrai STL Bite : essayé sur des arcades synthétiques seulement.
- [ ] **43.** Tissus mous : essayés sur le vrai cas, sans comparer les chiffres avec Blender. **Guide : comparé le 2026-12-29, mêmes chiffres** (`essais/parite_guide/`). Le bord du guide s'arrête maintenant juste à l'intérieur de ce qui est peint, comme dans Blender. Restent à comparer : sculpture, texte, guide qui suit le segment.
- [ ] **44.** Un deuxième patient. Tout a été essayé sur un seul cas.
- [ ] **45.** Une vraie impression : le fichier `.goo` est relu et contrôlé, rien n'a été imprimé.
- [ ] **46.** Splint final d'un cas segmentaire ; fabriquer un splint allégé en vrai.
- [ ] **47.** Trackpad et souris : les gestes de cette nuit étaient simulés.
- [ ] **48.** Un vrai PC Windows, avant l'étape 8 (machine virtuelle : fait, section Z).

## G. Idées pour la suite

- [ ] **49.** Superposer les empreintes sans cliquer de paires : ça a marché dans un essai.
- [x] **50.** Double-cliquer une coupe pour l'agrandir. Fait le 2026-12-29, pour la vue 3D aussi (points 71 et 72).
- [ ] **51.** Montrer en 3D où une pièce manque de supports ; poser un support à la main.
- [ ] **52.** Un seul modèle pour une arcade coupée en segments.
- [ ] **53.** Un module Implants.
- [ ] **54.** Tracer plus facilement le côté lingual de la BSSO.

## H. Actualiser (2026-12-29)

- [ ] **55.** Un bouton bleu « Actualiser » apparaît en haut à droite quand une nouvelle version est prête. Rien d'autre ne bouge à l'écran.
- [ ] **56.** « Modules » → « Actualiser toute seule » : éteint au départ. Allumé, elle s'actualise après 3 secondes sans y toucher. Le préfères-tu allumé ?

## I. Mandibule, seuils et repères (2026-12-29)

- [ ] **57.** « Nouveau cas » → « Ajuster la mandibule au CBCT » : l'os des branches et des condyles devient un peu plus épais, celui du corps bouge peu. Seuil de 370 HU, calculé sur le cas. Trop épais ou trop mince ? Change le seuil, puis « Recalculer ».
- [ ] **58.** L'ajustement remplit aussi l'intérieur de l'os (moelle) : le volume monte d'environ 38,9 à 46,1 cm³ sur le cas d'essai, sans que l'extérieur grossisse d'autant.
- [ ] **59.** Les repères, vis et guides déjà placés ne suivent pas l'ajustement : l'ajuster avant de planifier.
- [ ] **60.** Seuils par défaut 20, 43, 40, 40 % et dents lissées à 10. À 20 %, le maxillaire du cas d'essai garde deux petits morceaux détachés (0,3 et 0,1 cm³), signalés en orange.
- [ ] **61.** « Repères par IA » et l'import de repères sont retirés. J'ai compris que Rapide ou Précis reste pour la segmentation elle-même. Exact ?
- [ ] **62.** Liste des repères : la canine 33 est gardée avec la 43. Est-ce la bonne liste ?
- [ ] **63.** Un ancien cas garde les points retirés de la liste dans son fichier, mais ils ne sont plus affichés.
- [ ] **64.** Dans une coupe, un point se voit à 1 mm ou moins de la coupe. Le glisser déplace aussi les deux autres coupes. Assez, ou le montrer de plus loin ?

## J. Ressorts, peau et voies aériennes (2026-12-29)

- [ ] **65.** Les ressorts 16-46 et 26-36 apparaissent seuls quand les deux points sont placés dans « Repères » et que les deux empreintes sont superposées au CBCT. Un point à plus de 2 mm de son empreinte ne fait pas de ressort.
- [ ] **66.** Il faut trois ressorts pour asseoir : il en reste donc un à placer. Le ressort « Midline » pourrait venir de la même façon des points des milieux incisifs. Le veux-tu ?
- [ ] **67.** Un ressort de molaire supprimé revient si on déplace un de ses points ou si on superpose de nouveau une empreinte.
- [ ] **68.** « Peau et voies aériennes » : le seuil est trouvé dans l'image (-459 HU sur le cas d'essai) et se change ensuite.
- [ ] **69.** Voies aériennes : le pharynx seulement, sans le nez, les sinus ni la bouche. Est-ce la bonne limite ?
- [ ] **70.** Narines et bouche sont bouchées. Une partie de la mentonnière de l'appareil reste collée sous le menton, et les reflets du métal laissent de petites marques aux joues.

## K. Plein écran, fantôme du menton, outils à deux clics (2026-12-29)

- [ ] **71.** Double-clic sur une vue : elle prend toute la place des quatre, sans toucher au panneau de droite. Un autre double-clic ramène tout comme avant.
- [ ] **72.** Avec un outil ou un pinceau en main, le double-clic n'agrandit rien, car chaque clic sert à l'outil. Ctrl + Espace, souris sur la vue, le fait en tout temps, comme dans Blender.
- [ ] **73.** « Génioplastie : mouvement » → « Fantôme à la position de départ » : allumé au départ. Il disparaît quand le mouvement est verrouillé ou qu'on change de panneau.
- [ ] **74.** « Voir à travers la mandibule » : une seule case pour le trait, le mouvement et les vis. Opacité de 60 % pendant le mouvement et les vis, 45 % pendant le trait. Assez, trop ?
- [ ] **75.** Pendant qu'on place des vis, le segment du menton devient transparent lui aussi, pour voir la vis dans l'os.
- [ ] **76.** Vis, tube d'irrigation et renfort se forment sous la souris après le premier clic, avec leur longueur. À côté de la pièce, la forme pâlit : un clic là ne crée rien.
- [ ] **77.** Le texte et les ressorts montrent seulement une ligne jusqu'à la souris, pas les lettres. Veux-tu voir les lettres ?
- [x] **78.** Aperçu des traits de Le Fort et de BSSO sous la souris. Fait le 2026-12-29 (point 84).

## L. BSSO au milieu de l'os, aperçu des traits, intrados protégé (2026-12-29)

- [ ] **79.** BSSO : un point orange près du bord inférieur devient une sortie (orange foncé), les autres sont des entrées. Sans point en bas, le trait descend tout droit, comme avant.
- [ ] **80.** Entre l'entrée et la sortie, le trait passe au milieu de l'épaisseur. Sur le cas d'essai : à 0,4 mm du milieu à gauche et 0,1 mm à droite (valeur du milieu), trois segments du premier coup.
- [ ] **81.** Avec ce trait, le trait vertical descend jusqu'au milieu du bord inférieur, même si le point bleu du bas est plus haut.
- [x] **82.** **Nerf :** le trait reste au milieu de l'os, même s'il croise le canal du nerf. C'est connu et sans gravité dans cette simulation (décision du chirurgien, 2026-12-29) : le panneau n'avertit plus.
- [ ] **83.** Près d'une dent, le trait s'écarte vers la joue pour garder la distance réglée (2 mm), en laissant au moins 1 mm d'os. Il est alors moins au milieu.
- [ ] **84.** Le trait se forme sous la souris avant le clic, pour le Le Fort et la BSSO. Pour le Le Fort, c'est une ligne tant que les deux stops postérieurs ne sont pas placés.
- [ ] **85.** Guide : tout ce qu'on ajoute (manchon, pin, renfort, texte) s'arrête à 0,15 mm de l'os, soit le jeu de 0,10 mm plus 0,05 mm. L'intrados ne change pas ; les trous restent ouverts.
- [ ] **86.** Un manchon enfoncé loin dans l'os ne laisse aucun morceau dans la moelle ni derrière l'os.
- [ ] **87.** La chape n'est pas concernée : elle s'appuie exprès sur l'os et sur les dents. Un guide fait avant cette version est protégé dès sa prochaine modification.

## M. Segments proximaux et panneau du guide (2026-12-29)

- [ ] **88.** Un segment proximal se choisit d'un clic dans la vue, même si son os est verrouillé. Avant, le clic passait à travers.
- [ ] **89.** Glisser l'os du segment proximal le tourne autour de son condyle, dans tous les sens, jamais de translation. Les anneaux restent au condyle. G fait la même chose au clavier. Pour tourner la vue : deux doigts, ou glisser à côté de l'os.
- [ ] **90.** À moins de 10 mm du condyle, l'os ne sert pas de poignée : le bras de levier serait trop court.
- [ ] **91.** Le panneau du guide se ferme dès qu'on utilise un autre panneau, même « Objets » ou « Vue ». Trop souvent ?
- [ ] **92.** Dans le panneau du guide, cliquer sur le menton, le Le Fort ou un segment proximal ouvre le panneau de son mouvement, sauf si ce mouvement est verrouillé.
- [ ] **93.** La rotation condylienne se prépare seule dès que la mandibule est séparée et que les deux points de l'axe charnière sont placés. On peut les placer depuis ce panneau.

## N. Contour par points pour la zone du guide (2026-12-29)

- [ ] **94.** « 1. Zone sur l'os » offre deux façons : « Dessin » (comme avant, choix par défaut) et « Contour par points ». Laquelle par défaut ?
- [ ] **95.** Même allure que la courbe d'arcade : billes bleues, courbe olive. L'intérieur se colore en vert dès que le contour entoure une zone.
- [ ] **96.** Le premier point choisit l'os ; les autres restent dessus. Un clic sur la courbe ajoute un point entre deux ; glisser un point le corrige ; Retour annule le dernier geste.
- [ ] **97.** Terminer : cliquer le premier point, ou Entrée. Le contour est toujours fermé, même sans ce clic.
- [ ] **98.** Le guide s'arrête exactement sur la courbe, côté os. Son bord extérieur est adouci sur 3 mm pour ne pas suivre chaque bosse de l'os ; l'intrados n'est pas touché. Le « Dessin » garde le bord de Blender.
- [ ] **99.** Le contour se cache une fois le guide créé. « Tracer le contour » le ramène ; le guide pâlit pendant ce temps. Déplacer un point ne refait pas un guide déjà créé : il faut cliquer de nouveau « Créer le guide ».

## O. Mode création libre et fenêtre des mouvements (2026-12-29)

- [ ] **100.** « Mode création (guide) » reste identique ; il suit maintenant les modules Génioplastie et Orthognathique. « Mode création » est le nouveau panneau libre du module « Guides et atelier ».
- [ ] **101.** Un clic dans la vue choisit n'importe quel objet, même un os verrouillé. Ce qui vient du patient est copié tout seul au premier changement ; l'original est caché et intact.
- [ ] **102.** Unir des pièces qui ne se touchent pas : « Combler » par défaut, car rien ne bouge et l'ajustement sur le patient est gardé. « Rapprocher » glisse la pièce jusqu'au contact. Lequel par défaut ?
- [ ] **103.** Fente fermée jusqu'à 1 mm. Plus loin, l'application refuse et dit la distance.
- [ ] **104.** Comblé, le joint forme un petit bourrelet d'au plus 1 mm autour du contact. Un coup de « Lisser » l'adoucit. Trop visible ?
- [ ] **105.** Une pièce unie ou soustraite se reprend par sa croix, tant qu'on n'a pas sculpté. Prendre un pinceau fond les pièces ensemble (Cmd+Z les sépare de nouveau).
- [ ] **106.** Couper garde un côté ; « Garder les deux » fait de l'autre moitié un objet à part.
- [ ] **107.** Formes : un clic les pose, sur une surface ou dans le vide ; on tape ensuite les dimensions. Dimensions de départ : cylindre 5 × 20 mm, bloc 20 × 20 × 10 mm, sphère 10 mm.
- [ ] **108.** « Socle sous la pièce » : un bloc plat de 5 mm, le bas de l'écran est le bas du socle. Il reste séparé jusqu'à « Unir ».
- [ ] **109.** Zone : pousser ou creuser d'une distance, ou en faire une coque (jeu 0,10 mm, épaisseur 3 mm).
- [ ] **110.** Un STL aux faces à l'envers est remis à l'endroit au premier outil.
- [ ] **111.** « Alléger » enlève des triangles sans bouger la surface de plus de 0,02 mm.
- [ ] **112.** Une surface ouverte quelconque peut être fermée sur un socle, pas seulement une empreinte. Pas essayé dans la fenêtre.
- [ ] **113.** La fenêtre des mouvements se prend n'importe où et suit la souris. Elle reste dans la vue 3D et garde sa place d'une séance à l'autre. Double-clic : retour en bas à droite.
- [ ] **114.** Tirer un coin agrandit ou réduit tout, texte compris. Elle ne paraît toujours que pendant un mouvement non verrouillé.

## P. Séparer les pièces d'un STL (2026-12-29)

- [ ] **115.** « Séparer les pièces », en haut de « Mode création » : chaque objet du fichier devient un objet à part, avec sa couleur. L'original est caché et intact.
- [ ] **116.** Les objets s'appellent « nom · 1 », « nom · 2 »…, du plus grand au plus petit : un STL ne garde pas les noms de Blender. À renommer dans « Objets ».
- [ ] **117.** Deux objets qui se touchent par un bord ou une face sont séparés aussi. Deux objets unis dans Blender avant l'export restent ensemble.
- [ ] **118.** Une cavité reste avec l'objet qui l'entoure. Ce qui mesure moins de 2 mm va dans un objet « miettes », caché. Bonne limite ? 60 objets au plus ; les plus petits en trop vont avec les miettes.
- [ ] **119.** « Réparer » fond les objets contenus l'un dans l'autre ; l'application le dit maintenant. Sur une copie déjà fondue, « Séparer les pièces » reprend l'original.

## Q. Brancher un assistant (2026-12-29)

- [ ] **120.** « Copier pour une conversation » : un message à coller dans une conversation Claude Code, même déjà ouverte. Elle passe par le Terminal pour voir la fenêtre et donner des commandes. Le message ne contient pas la clé.
- [ ] **121.** « Copier la commande pour le Terminal » : une seule fois. Les conversations ouvertes ensuite ont les outils d'elles-mêmes, dans tous les dossiers.
- [ ] **122.** La clé reste la même d'une séance à l'autre (avant : neuve à chaque fois, donc le branchement se perdait). L'accès reste éteint tant qu'on ne clique pas « Brancher un assistant ».
- [ ] **123.** Deux fenêtres branchées : chacune a sa porte ; « Copier pour une conversation » mène à la dernière branchée.
- [ ] **124.** Copier et coller passent maintenant par le presse-papiers du Mac, partout dans l'application. Coller dans un champ avec Cmd+V : pas encore essayé à la main.

## R. Sangle, arrondi, miroir et enveloppe (2026-12-29)

- [ ] **125.** Sangle, dans « Trous, tubes et sangle » : la bande se forme sous la souris, de point en point. Clic sur le premier point : boucle fermée. Un point bleu se glisse pour corriger. Départ : plate, 10 × 3 mm, bords arrondis de 1 mm. Bonnes dimensions ?
- [ ] **126.** La sangle est un objet à part, un peu enfoncée dans la pièce : « Unir à la pièce » donne un seul morceau, sans bourrelet.
- [ ] **127.** « Arrondi des bords », à côté des dimensions du cylindre et du bloc : 0 = arête vive, comme avant. Vérifié par les tests, pas essayé à la souris.
- [ ] **128.** « Miroir » : plan médian du cas quand le référentiel est construit, sinon trois clics ; la copie se dessine en bleu avant le troisième. L'original ne bouge pas. Par plan médian : vérifié par les tests, pas dans la fenêtre.
- [ ] **129.** « Enveloppe autour de l'objet », en bas de « Zone choisie » : on glisse une ligne là où elle doit s'arrêter, le haut de l'écran est couvert. Départ : jeu 1 mm, épaisseur 3 mm, lissage 40 mm. Bonnes valeurs ?
- [ ] **130.** Violet = surface inventée, sans rien de mesuré dessous (dôme absent, mais aussi creux enjambés). Le violet reste sur les copies et les miroirs. Un STL exporté ne garde pas la couleur.
- [ ] **131.** L'enveloppe reconnaît où l'examen s'arrête : faces plates, et cylindre avec cônes d'un CBCT. Elle continue par-dessus. Essayé sur une tête inventée et une peau de CBCT anonymisée.
- [ ] **132.** Quand l'examen s'arrête aux sourcils, la hauteur du crâne est devinée, probablement trop basse. Faut-il un réglage pour tirer le dessus vers le haut ?
- [ ] **133.** Un artéfact ou un appui-tête compris dans la peau est enveloppé avec elle : nettoyer la peau avant.

## S. Carte d'épaisseur (2026-12-30)

- [ ] **134.** « Carte d'épaisseur », dans « Vérifier et exporter », pour toutes les pièces : rouge sous le minimum, puis orange et jaune jusqu'au double. La valeur se lit sous la souris. Affichage seulement ; les couleurs partent quand le panneau se ferme ou qu'on prend un pinceau.
- [x] **135.** Départ : 1,0 mm, gardé par le chirurgien (2026-12-30), qui l'ajuste lui-même dans le panneau. Ce n'est pas une valeur vérifiée pour sa résine. Le chiffre choisi est gardé d'une séance à l'autre.
- [ ] **136.** « Échelle d'impression » : à 50 %, une paroi de 2 mm compte pour 1 mm. Revient à 100 % à chaque ouverture, exprès.
- [ ] **137.** Un bouton par endroit mince, du plus mince au plus épais (12 au plus) : la vue y va. « caché » : l'endroit est à l'intérieur ou derrière ; « Coupe et analyses » le découvre.
- [ ] **138.** Une arête d'au moins 45° n'est pas comptée comme mince ; un bord plus effilé l'est. Bonne limite ?
- [ ] **139.** Mesurée tous les 0,5 mm (plus espacé sur une très grande pièce, et c'est dit) : un défaut plus petit peut échapper. Les points de moins de 1 mm² sont comptés, sans bouton.
- [ ] **140.** Une mandibule segmentée anonymisée donne 68 endroits sous 1,0 mm, dont de petites cavités internes. Utile sur un guide ou un splint ; trop bavard sur un os ?

## T. Aligner deux objets et remplacer une partie (2026-12-30)

- [ ] **141.** « Aligner deux objets », dans « Mode création » : c'est le « Swap d'objets » de l'add-on, en deux volets. L'objet à amener est toujours une copie bleue « (à placer) » ; l'original est caché et intact.
- [ ] **142.** Paires de points : un clic sur l'objet à amener, puis au même endroit sur l'autre. Trois paires au moins, bien écartées. Un point se glisse pour corriger ; l'écart restant est affiché.
- [ ] **143.** « Adapter aussi la taille » est coché au départ, comme dans l'add-on. À décocher pour deux objets déjà à la bonne grandeur (deux empreintes, une plaque) : pas bon départ pour la clinique ?
- [ ] **144.** « Partie à garder » : une ligne glissée à travers l'objet, le vert est exactement ce qui restera, coupé à plat et refermé. « Autre côté » et « Ajuster » (flèches et anneaux) la corrigent.
- [ ] **145.** Ensuite, au choix : « Unir », « Soustraire », ou « Remplacer une partie » (la ligne rouge dit où l'objet de départ s'arrête).
- [ ] **146.** Le raccord est une surface inventée, lisse. Ses réglages de départ sont ceux de l'add-on : transition 3 mm, base ajustée au col, finesse 0,08 mm.
- [ ] **147.** « Adoucir au pinceau » ne touche que la nouvelle partie. « Continuer avec un autre objet » garde ce qui est fait.
- [ ] **148.** Parité avec l'add-on sur des formes inventées : mêmes triangles gardés, volume à 0,03 % près. Au creux du raccord, l'écart va jusqu'à 0,18 mm, pour 0,10 visé (`essais/parite_swap`). Pas encore essayé sur un vrai buste ni un vrai condyle.
- [ ] **149.** S agrandit l'objet choisi, comme dans Blender. Une copie est faite si l'objet vient du patient.

## U. « Modèle imprimé » : tous les outils du mini planner pour DO (2026-12-30)

- [ ] **150.** Demande du chirurgien : le module « Modèles imprimés » remplace le mini OMFS Planner pour DO. Fermer le scan, la barre et le texte existaient déjà. Ajoutés : couper en segments, exporter tout, utiliser un STL déposé sous n'importe quel nom.
- [ ] **151.** « Couper en segments », « Choisir les traits » : vue de dessus, incisives en haut. Le trait jaune suit la souris ; un double-clic le pose. Les pointillés noirs entre les dents se choisissent d'un clic, et un clic sur un trait orange l'enlève.
- [ ] **152.** Le reste de la scène est caché pendant qu'on choisit les traits. Les segments se colorent à mesure, exactement comme ils seront coupés.
- [ ] **153.** « Séparer les segments » : sans épaisseur de coupe, chaque segment est un solide fermé sur la même base. La barre de renfort n'y est pas. Le modèle entier est gardé, caché ; « Annuler la séparation » le ramène avec les mêmes traits.
- [ ] **154.** Les textes déjà gravés sur le modèle restent sur les segments (le mini planner les perdait). Dans un segment, ils ne se modifient plus : mieux vaut écrire après la coupe.
- [ ] **155.** Seul le modèle du haut se coupe, comme dans le mini planner. « Haut » ou « Bas » se choisit à la main si le nom du fichier ne le dit pas.
- [ ] **156.** « Exporter tous les modèles » : ce qui est visible est coché. Chaque fichier est relu et vérifié. Un fichier que l'application n'a pas écrit n'est jamais écrasé (« _imprimable » est ajouté au nom).
- [ ] **157.** Parité avec le mini planner sur des arcades synthétiques : mêmes traits, volumes à 0,41 % près (`essais/parite_segments`). Le mini planner peut laisser une lamelle sans épaisseur au milieu du palais, quand il y a deux traits du même côté : à corriger là-bas s'il sert encore.
- [ ] **158.** Essayé aussi sur l'arcade du cas anonymisé : 15 traits proposés, coupe en un quart de seconde. À juger par le chirurgien : la place des traits proposés. Rien n'a encore été imprimé.

## V. Segmentation plus fidèle des dents et des os (2026-12-30)

- [ ] **159.** Demande du chirurgien : une IA locale plus juste, surtout pour les dents. Le réseau est le même ; ce qu'on lui montre et ce qu'on fait de sa réponse a changé (`ia/segmenter.py`).
- [ ] **160.** Cause des plus grosses erreurs : un scan enregistré en coupes sagittales ou coronales était donné couché au réseau. Il est maintenant remis à l'endroit. Tout ancien cas de ce type est à refaire, dans l'add-on aussi : l'erreur y est encore.
- [ ] **161.** Les dents sont regardées une deuxième fois, agrandies de 1,2, puis leur contour est calé sur l'image. Près de l'os, le réseau garde le dernier mot.
- [ ] **162.** Un seul mode, environ 3 minutes, à la place de « Précis » et « Rapide » : le chirurgien utilise toujours le rapide (dit le 2026-12-30), c'est donc lui la référence. Les vues en miroir n'apportaient rien de mesurable aux dents.
- [ ] **163.** « Dents à vérifier » : l'application dit s'il reste de l'émail donné à aucune dent, et où (« devant, en bas »). Elle se tait quand les densités du scan ne permettent pas de le savoir.
- [ ] **164.** « Refaire » apparaît quand la segmentation vient de l'ancien programme. L'ancienne est gardée à côté (« _probabilites_avant »).
- [ ] **165.** La pulpe est remplie : une dent est un solide plein. À dire si la chambre pulpaire doit rester visible.
- [ ] **166.** Seuils et lissages choisis par le chirurgien gardés (40 %, 10) : mesurés, ils conviennent encore.
- [ ] **167.** Mesuré sur deux scans seulement (`essais/segmentation_dents`). Les racines et le canal n'ont été jugés qu'à l'œil.
- [ ] **168.** À décider : télécharger le modèle « teeth » de TotalSegmentator (une dent à la fois, avec son numéro) pour le comparer. Ses images d'apprentissage sont réservées à un usage non commercial.

## W. Une dent à la fois, et le canal (2026-12-30)

- [ ] **169.** « Une dent à la fois », dans « Segmentation à vérifier », sous « Dents du haut » et « Dents du bas » : chaque dent devient un objet. Un deuxième clic remet l'arcade en une pièce.
- [ ] **170.** Les numéros sont proposés seulement quand le compte est sûr (dix dents entre les deux premières molaires, aucun espace). Ils restent à vérifier.
- [ ] **171.** L'arcade d'origine est cachée et continue de servir au reste (recalage, coupes, marges). Les dents séparées sont de simples objets : elles ne suivent pas encore les mouvements des mâchoires. À dire si elles le devraient.
- [ ] **172.** À faire avant « Valider » : ensuite les voxels ne sont plus en mémoire, et le bouton disparaît.
- [ ] **173.** Le modèle « teeth » de TotalSegmentator (point 168) devient moins utile : les dents sont déjà séparées sans lui. Il reste intéressant pour la pulpe et comme deuxième avis.
- [x] **174.** Canal mandibulaire : continu des deux côtés. Mais sur le cas anonymisé, dans la moitié avant, l'image ne le montre presque pas : sa position vient surtout de l'IA. C'est maintenant montré : section X.

## X. Canal lu ou deviné (2026-12-30)

- [ ] **175.** Le canal a deux couleurs, en 3D et dans les coupes : la sienne là où le scan montre sa paroi, turquoise là où l'IA l'a deviné. Toujours affiché quand le CBCT est dans le cas, sans bouton. À dire si c'est trop.
- [ ] **176.** La légende et les longueurs sont dans « Segmentation à vérifier » et dans « Génioplastie : trait ». Une distance mesurée sur un bout deviné porte « (deviné ici) ». La marge de 4 mm ne change pas.
- [ ] **177.** À juger sur les coupes : est-ce que la limite entre les deux couleurs tombe là où le chirurgien cesse de voir le canal ? Les zones de l'essai ont été jugées par l'assistant seulement.
- [ ] **178.** Prudent exprès : dans le doute, il dit « deviné ». L'entrée du canal, en haut, est dite « devinée » même quand elle se voit, parce que l'os y est ouvert.
- [ ] **179.** Dans un os très poreux, un bout deviné peut passer pour lu par hasard (jusqu'à 7 % sur des images inventées). « Lu » ne veut pas dire « exact ».
- [ ] **180.** Pas encore branché : la BSSO et les vis n'affichent pas la mention. À dire si ce serait utile.

## Y. Traits entre les dents et assise de l'occlusion (2026-12-30)

- [ ] **181.** Les traits proposés lisent maintenant les dents elles-mêmes, sans gencive ni palais : 25 contacts sur 25, aucun trait de trop, sur les deux arcades données par le chirurgien (`essais/occlusion_seule`). Même lecture dans « Assise de l'occlusion » et dans « Modèle imprimé ».
- [ ] **182.** Réglé sur quatre arcades seulement. À essayer : dent absente, couronne, appareil orthodontique complet, dent très chevauchée.
- [ ] **183.** L'assise demande deux ressorts, par exemple les deux canines, au lieu de trois. Trois restent nécessaires si les dents ne sont pas reconnues.
- [ ] **184.** L'arcade part à plat et ne bascule plus. Parmi plusieurs départs, elle garde la place qui a le plus de contact, à droite, à l'avant et à gauche.
- [ ] **185.** « Surplomb horizontal » et « Surplomb vertical » sont affichés sous « Chevauchement », de bord à bord des incisives centrales. À dire si cette façon de mesurer convient. Aucune valeur visée n'est imposée, seulement qu'ils soient positifs ; le départ sans indication est à 2 et 2 mm.
- [ ] **186.** Une classe III ou un bout à bout voulu : l'assise cherche un surplomb positif et s'y opposera. Passer par « Ajuster le haut », puis « Reprendre d'ici ».
- [ ] **187.** Reste à mieux faire : jusqu'à 1,6 mm d'écart aux molaires avec des clics à 1 mm près, 2,6 mm avec des clics à 2 mm.
- [ ] **188.** Un segment déjà bien en contact reste en place si l'application ne trouve pas mieux.

## Z. Version Windows (2026-12-30)

Fabriquée sur le Mac (`distribution/windows.sh`), essayée dans une machine virtuelle Windows 11 ARM, sur des formes inventées seulement. Les 185 tests passent dans Windows ; un parcours de 60 commandes (génioplastie, guide, BSSO, occlusion, gouttière, modèle, atelier) donne les mêmes réponses et les mêmes mesures que sur le Mac. Essayés aussi : boîtes ouvrir et enregistrer, glisser-déposer simulé, fermeture sans enregistrer, plantage et récupération, « Actualiser ».

- [ ] **189.** Un vrai PC reste à essayer : vitesse 3D, souris, vraie carte graphique. Le chemin DirectX 12 des vrais PC n'a été vu qu'avec la carte logicielle de Windows.
- [ ] **190.** L'exécutable n'est pas signé : Windows affiche « Windows a protégé votre ordinateur » (Informations complémentaires, puis Exécuter quand même). La signature est payante.
- [ ] **191.** La segmentation par IA sous Windows n'est pas vérifiée ; les unités Hounsfield marchent.
- [ ] **192.** « Maillage » (W) marche maintenant sous DirectX 12, sans composant à ajouter. Le bouton reste absent avec OpenGL, donc dans la machine virtuelle.
- [ ] **193.** Corrigé sur les deux systèmes : avec un assistant branché, l'application redessinait sans arrêt et occupait un cœur entier du Mac.
- [ ] **194.** Le choix d'un dossier utilise l'ancienne boîte de Windows, peu pratique. Glisser le dossier dans la fenêtre est plus simple. À remplacer si elle gêne.
