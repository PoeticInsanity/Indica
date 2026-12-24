# Paramètres conseillés

`Docs / Lanceur / Paramètres conseillés`

Ce que le lanceur choisit pour votre PC, comment il le choisit, et comment y revenir.

**Sur cette page :** [Ce que choisit le lanceur](#ce-que-choisit-le-lanceur) · [Sur la page d'un jeu](#sur-la-page-dun-jeu) · [Ce que conseille le lanceur](#ce-que-conseille-le-lanceur) · [Console et mémoire de streaming](#console-et-mémoire-de-streaming) · [Les cartes de 6 Go](#les-cartes-de-6-go) · [Mode de mise à l'échelle et génération d'images](#mode-de-mise-à-léchelle-et-génération-dimages)

## Ce que choisit le lanceur

D'après la carte graphique, sa mémoire vidéo et la mémoire du PC, le lanceur détermine trois choses pour ce PC : la console, la mémoire de streaming et les réglages d'image qu'il conseille. Rien n'est choisi tant que la carte ou la mémoire est inconnue.

- **Premier démarrage.** À l'étape **Ce PC**, le lanceur règle la console des nouveaux jeux et la mémoire de streaming. L'étape suivante, **Image**, demande de quel préréglage partent les nouveaux jeux, dans cet ordre : **Series S**, **Series X**, **Ultra** ou **Ultrawide**. Si vous la passez, c'est **Ultra**, le préréglage marqué **pour ce PC**. Un jeu déjà lancé garde ses paramètres.
- **Un jeu ajouté plus tard** part de ce même préréglage, fait pour ce PC.
- **En jeu**, le menu (F10) a les mêmes préréglages, avec les mêmes valeurs. Voir [Paramètres rapides](f10-quick.fr.md).

## Sur la page d'un jeu

**Paramètres du jeu** s'ouvre sur **Paramètres rapides**, avec en haut un préréglage pour toute l'image.

- **Ultra** est marqué **pour ce PC** par défaut ; choisissez-le ou un autre préréglage fourni dans la liste. **Annuler** remet ce que vous aviez, jusqu'au changement suivant.
- Changez un paramètre que le préréglage tient et son nom devient **Personnalisé**, avec son point de départ : **Depuis Ultra, 2 paramètres modifiés**. **Rétablir** revient au préréglage ; **Enregistrer** garde votre mélange comme un préréglage à vous.
- Un préréglage fourni règle les valeurs décrites dans [Paramètres rapides](f10-quick.fr.md) ; les autres lignes de préréglage reviennent à leur valeur par défaut, et tout le reste ne change pas.

L'**Aperçu** prévient quand les paramètres sont trop lourds pour cette carte :

- le jeu tourne sans mise à l'échelle à 1440 lignes ou plus, sur une carte qui en a besoin (**Aucune mise à l'échelle en 3840 × 2160**), sauf si votre dernière partie tenait déjà la cible ci-dessous ;
- ou votre dernière partie a tourné sous 30 FPS avec un paramètre plus lourd que le conseillé.

**Paramètres du jeu**, à côté de l'avertissement, ouvre la page où les changer. La croix le ferme jusqu'au prochain démarrage du lanceur.

## Ce que conseille le lanceur

Le lanceur détermine ces valeurs conseillées pour ce PC, les garde dans le bloc `recommended` de `graphics.json` et s'en sert pour ses avertissements. Les réglages d'un nouveau jeu partent de ces valeurs avant l'application du préréglage choisi. Les quatre préréglages fournis sont décrits dans [Paramètres rapides](f10-quick.fr.md).

| Paramètre | Sur ce PC |
| --- | --- |
| **Mise à l'échelle** | DLSS sur une carte NVIDIA RTX, XeSS sur une carte Intel qui l'accepte, FSR sur les autres |
| **Mode de mise à l'échelle** | D'après la cadence de base, [plus bas](#mode-de-mise-à-léchelle-et-génération-dimages) |
| **Génération d'images** | Désactivée, ou ×2 quand une mesure sur ce PC la demande, [plus bas](#mode-de-mise-à-léchelle-et-génération-dimages) |
| **NVIDIA Reflex**, ou l'option de latence propre à la carte | Activé |
| **Lancer de rayons** | Activé avec une carte DXR 1.1, désactivé sur une Intel Arc |
| **Détail des textures** | **Complet** dès 12 Go de mémoire vidéo, **1 niveau en moins** dès 8 Go, **2 niveaux en moins** en dessous. Une carte de 8 Go reste à **1 niveau en moins** |
| Qualité des ombres et du lancer de rayons | Celle du jeu |
| **Distance d'affichage**, **Densité de la foule**, **Densité du trafic** | 100 % |

## Console et mémoire de streaming

| Mémoire vidéo et mémoire | Console | Mémoire de streaming |
| --- | --- | --- |
| 16 Go et 32 Go ou plus | Series X | **Celle du jeu** |
| 12 Go et 32 Go ou plus | Series X | 5 000 Mo |
| 8 Go et 16 Go ou plus | Series S | **Celle du jeu** |
| Moins | Series S | 3 500 Mo |

- Une Radeon RX 6000 ou 7000 demande 16 Go de mémoire vidéo pour la Series X.
- Les cartes de PC portable, les GeForce RTX 20, les Radeon RX 9000 et les Intel Arc reçoivent la Series S, qu'elles font tourner avec plus de fluidité.
- Sans Resizable BAR, la mémoire de streaming et le détail des textures suivent la taille de mémoire vidéo du dessous : 16 Go comptent comme 12, 12 comme 10, 10 comme 8, 8 comme 6. Une carte de 12 Go sans Resizable BAR reçoit 4 000 Mo en Series X.
- La mémoire est celle installée dans le PC, même quand la puce graphique du processeur en retire jusqu'à 3 Go à Windows, comme sur beaucoup de PC portables. Au-delà de 3 Go, c'est ce que Windows peut utiliser qui compte.
- Une mémoire de streaming que vous choisissez reste la vôtre. Celle que pose le lanceur suit son choix à chaque démarrage. Les deux se trouvent dans **Paramètres du jeu** › **Graphismes** › **Mémoire**, pour tous vos jeux.

> [!NOTE]
> Chaque console a ses propres shaders. Ils se préparent la première fois que le jeu passe sur elle ; revenir à l'autre console retrouve les siens prêts.

## Les cartes de 6 Go

GeForce RTX 2060, RTX 3050 6 Go, GTX 1660, Arc A380. Windows laisse au jeu un peu plus de 5 Go d'une telle carte, et moins avec un navigateur ouvert. Ce que le lanceur conseille pour une telle carte est plus léger :

- la console **Series S**, et 1080 lignes affichées au plus, quel que soit l'écran ;
- le mode de mise à l'échelle **Performance** pour l'image conseillée (960 × 540 à dessiner en 1080p), les textures deux niveaux en dessous et pas de génération d'images ;
- **les nouveaux jeux partent quand même du préréglage choisi au premier démarrage — Ultra par défaut.** Ultra garde ses valeurs fixes (DLSS Quality, textures complètes, sans réduction automatique).

Chacun de ces choix reste à vous. En jeu, quand la carte est pleine, le moteur y garde ce qui se dessine et les structures du lancer de rayons, et déplace d'abord les textures et les tampons du jeu vers la mémoire du PC.

`COROQ_SIX_GB_CARD=0`, posé avant de démarrer le lanceur, empêche le mode de mise à l'échelle conseillé de descendre jusqu'à 540 lignes sur une carte de 6 Go ; la carte suit toujours le reste des règles de sa mémoire.

## Mode de mise à l'échelle et génération d'images

La base est la cadence sans génération d'images. Le lanceur choisit le mode de mise à l'échelle le plus fin dont la base tient la cible.

1. **Cible.** 45 FPS en Series X, où le jeu tourne à 60, et 30 en Series S. Là où la cadence du jeu est de 30, une base de 28,5 compte comme la tenant.
2. **Modes.** Du plus fin : Qualité, Équilibré, Performance, et DLAA (natif avec FSR) une fois une partie mesurée sur une carte de plus de 8 Go. Seulement les modes qui rendent 720 lignes ou plus : en 1080p, Qualité ou DLAA. Une carte de 6 Go descend jusqu'à 540 lignes : en 1080p, Performance aussi. Jamais Ultra performance.
3. **Choix.** Le mode le plus fin dont la base atteint la cible. Un mode plus fin reste aussi quand sa base fait 30 ou plus et que le mode le plus léger gagnerait moins de 10 %. Sinon, le mode le plus léger permis.
4. **Génération d'images.** ×2 seulement quand une partie a été mesurée, que la base du mode choisi est entre 40 et 45, et que la carte fait le ×2 et a plus de 8 Go. Sinon désactivée, et jamais en Series S.

D'où vient la base :

- **Après une partie sur cette carte** : la base mesurée pendant votre dernière partie, sur 2 minutes ou plus de jeu dans le monde (menus et chargements exclus), sur la console choisie par le lanceur, et avec le lancer de rayons activé quand il est conseillé. Les autres modes sont déduits de cette mesure.
- **Avant** : une estimation pour la famille de la carte, tirée des résultats de benchmark. Une carte hors de la liste suit sa mémoire.

Dans les deux cas, la base n'est jamais comptée au-dessus de la cadence du jeu lui-même. Après une partie, la mesure peut changer les réglages d'image conseillés ; les avertissements et les nouveaux jeux prennent les nouvelles valeurs.
