# OMFS Planner, l'application

Planification chirurgicale virtuelle et conception de guides imprimés en 3D, en chirurgie maxillo-faciale : la version
autonome d'[OMFS Planner](https://github.com/thomaslgiguere-tech/omfs-planner), sans Blender. Gratuite et libre.

> **Version préliminaire, à l'essai.** Outil de recherche et d'enseignement, **pas un dispositif médical homologué**. Aucun guide
> fait avec cette application n'a encore été imprimé. Chaque plan et chaque guide doivent être vérifiés par le chirurgien.
> Pour un vrai cas, l'add-on Blender reste l'outil de référence.

## Installation (Mac à puce Apple, macOS 14 ou plus récent)

Une ligne à coller dans le Terminal. La relancer fait la mise à jour.

```sh
curl -fsSL https://raw.githubusercontent.com/thomaslgiguere-tech/omfs-planner-app/main/distribution/installer_mac.sh | sh
```

À la main : [OMFS-Planner-Mac.zip](https://github.com/thomaslgiguere-tech/omfs-planner-app/releases/latest/download/OMFS-Planner-Mac.zip),
à décompresser puis à glisser dans Applications. L'application n'est pas signée par Apple : à la première ouverture, macOS la bloque.
Réglages Système › Confidentialité et sécurité › **Ouvrir quand même**, une seule fois.

Windows 10 ou 11 : téléchargez `OMFS-Planner-Windows.zip` dans la [dernière version](https://github.com/thomaslgiguere-tech/omfs-planner-app/releases/latest), choisissez « Extraire tout », puis double-cliquez `OMFS Planner.exe`. Rien d'autre à installer. Essayée dans une machine virtuelle, pas encore sur un vrai PC. Pour la fabriquer depuis un Mac : `distribution/windows.sh`.

## Utilisation

Glissez un dossier de cas (CBCT en DICOM, os segmentés et empreintes en STL) dans la fenêtre, puis suivez les panneaux de droite, de
haut en bas : référentiel, génioplastie, Le Fort et BSSO, occlusion, splints, guide, impression. L'interface est en français.

Le panneau « Mode création » sert aussi d'atelier libre pour n'importe quel STL : unir (en fermant les petites fentes), soustraire, couper,
sculpter, polir, ajouter un socle, du texte ou des trous, aligner deux objets par points, poser une sangle, faire un miroir ou une enveloppe,
et voir en rouge ce qui est trop mince pour l'impression.

La segmentation par IA est facultative et séparée : l'application utilise celle d'OMFS Planner ou de
[Segmentator](https://thomaslgiguere-tech.github.io/Meshmixer-project/segmentator/) si elle est installée. Sans elle, l'os, la peau et les
voies aériennes se font par unités Hounsfield.

## Données des patients

Tout reste sur l'ordinateur : pas de télémétrie, aucun scan envoyé. L'accès pour un assistant IA (MCP) est désactivé par défaut ;
si vous l'activez, l'assistant peut envoyer en ligne ce qu'il voit : réservez-le aux cas anonymisés.
Ne joignez jamais de données de patients à une issue ou à une pull request.

## Pour les développeurs

Rust, egui, wgpu et [Manifold](https://github.com/elalish/manifold). Il faut Rust et cmake : `cargo run --release -p app`. L'application Mac se
fabrique avec `distribution/mac.sh`. Le plan est dans [docs/plan.md](docs/plan.md), ce qui reste à vérifier dans
[docs/journal.md](docs/journal.md).

## Licence

[GPL 3 ou ultérieure](LICENSE). Créé par Thomas Lafontaine-Giguère, DMD. Les licences des composants sont dans l'application
(`Contents/Resources/LICENCES-TIERCES.txt`).
