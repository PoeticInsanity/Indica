# Paramètres conseillés

`Docs / Lanceur / Paramètres conseillés`

Ce que le lanceur choisit pour votre PC, comment il le choisit, et comment y revenir.

**Sur cette page :** [Ce que choisit le lanceur](#ce-que-choisit-le-lanceur) · [Sur la page d'un jeu](#sur-la-page-d-un-jeu) · [Les six préréglages](#les-six-préréglages) · [Console et mémoire de streaming](#console-et-mémoire-de-streaming) · [Les cartes de 6 Go](#les-cartes-de-6-go) · [Mode de mise à l'échelle et génération d'images](#mode-de-mise-à-l-échelle-et-génération-d-images)

## Ce que choisit le lanceur

D'après la carte graphique, sa mémoire vidéo et la mémoire du PC, le lanceur détermine trois choses pour ce PC : la console, la mémoire de streaming et les réglages conseillés qui guident ses avis. Rien n'est choisi tant que la carte ou la mémoire est inconnue.

- **Premier démarrage.** À l'étape **Ce PC**, le lanceur règle la console des nouveaux jeux et la mémoire de streaming. L'étape suivante, **Graphismes**, demande de quel préréglage partent les nouveaux jeux : **Series S**, **Series X**, **PS5 Pro**, **Ultra**, **Ultrawide** ou **Ultrawide Max**. Si vous la passez, c'est **Ultra**, marqué **pour ce PC**. Un jeu déjà lancé garde ses paramètres.
- **Un jeu ajouté plus tard** part de ce même préréglage.
- **En jeu**, le menu (F10) a les mêmes préréglages, avec les mêmes valeurs. Voir [Paramètres rapides](f10-quick.fr.md).

## Sur la page d'un jeu

**Paramètres du jeu** s'ouvre sur **Paramètres rapides**, avec en haut un préréglage pour tous les graphismes.

- Choisissez **Ultra**, marqué **pour ce PC**, ou un autre préréglage fourni, pour prendre ces réglages. **Annuler** remet ce que vous aviez, jusqu'au changement suivant.
- Changez un paramètre que le préréglage tient et son nom devient **Personnalisé**, avec son point de départ : **Depuis Ultra, 2 paramètres modifiés**. **Rétablir** revient au préréglage ; **Enregistrer** garde votre mélange comme un préréglage à vous.
- Un préréglage contient le mode d'affichage, la résolution, la limite de FPS et les réglages graphiques qu'il nomme ; ce qu'il ne nomme pas revient à son défaut. Les préréglages fournis **Series S**, **Series X** et **PS5 Pro** choisissent aussi leur Console. Votre écran, vos touches, le son, la langue et la limite de VRAM restent tels quels.

L'**Aperçu** prévient quand les paramètres sont trop lourds pour cette carte :

- le jeu tourne sans mise à l'échelle en 1440p ou plus, sur une carte qui en a besoin (**Aucune mise à l'échelle en 3840 × 2160**), sauf si votre dernière partie tenait déjà la cible ci-dessous ;
- ou votre dernière partie a tourné sous 30 FPS avec un paramètre plus lourd que le conseillé.

**Paramètres du jeu**, à côté de l'avertissement, ouvre la page où les changer. La croix le ferme jusqu'au prochain démarrage du lanceur.

L'**Aperçu** dit aussi quand le jeu **risque de dépasser la mémoire vidéo**, avec l'estimation et ce que la carte peut donner. **Réduire pour tenir** change alors le strict nécessaire, dans cet ordre, et s'arrête dès que l'estimation ne dépasse plus la carte : DLSS 5, Ray Reconstruction, Frame Warp et le modèle DLSS, la génération d'images, le mode de mise à l'échelle, et le ray tracing en dernier.

- Le mode de mise à l'échelle descend au plus jusqu'à **Performance**, et jamais sous une hauteur de rendu de 720 lignes (540 sur une carte de 6 Go). Il ne bouge pas quand couper le ray tracing suffit à lui seul.
- Quand le mode de mise à l'échelle ou le ray tracing doit changer, l'avertissement le nomme avant le clic. Rien ne change sans ce clic, et **Annuler** remet tout en place.
- Couper le ray tracing libère 0,6 Go en Series S et 0,8 Go en Series X, mesuré sur une GeForce en 1080p avec DLSS Qualité. Le changement compte à partir du prochain lancement.

## Les six préréglages

Les préréglages fournis, dans l'ordre de la liste. [Paramètres rapides](f10-quick.fr.md) a la même liste en jeu.

| Préréglage | Ce que vous obtenez |
| --- | --- |
| **Series S** | Comme sur Xbox Series S : profil console Series S et ses propres valeurs console, ni mise à l’échelle ni génération d’images, textures complètes et 30 FPS prévus par le jeu. |
| **Series X** | Même image que sur Xbox Series X : profil console Series X et ses propres valeurs console, ni mise à l’échelle ni génération d’images, textures complètes et 30 FPS prévus par le jeu. |
| **PS5 Pro** | Préréglage natif 1440p de style 1.5.1 : DLAA, génération d’images fixe ×2, limite de 30 FPS et profil console Series X, sans modification de l’affichage (16:9 natif) ; distinct d’Ultrawide. |
| **Ultra**, pour ce PC | Le réglage Ultra d’Indica pour les cartes graphiques confortables : DLSS Quality, génération d’images fixe ×2, Ray Reconstruction avec réflexions et ombres brutes, réflexions complètes, anisotropie 16×, textures complètes et limite de 30 FPS du jeu. Les options graphiques du jeu utilisent leurs niveaux effectifs réels, les options sans effet étant poussées au maximum. |
| **Ultrawide** | Préréglage ultra-large avec DLSS Quality, génération d’images fixe ×2 et les réglages bruts de ray reconstruction d’Ultra, configuré pour un écran 32:9 sans bordure (5120×1440 ; validation matérielle sur RTX 4090 à venir). |
| **Ultrawide Max** | Les réglages corrigés d’Ultra avec DLSS Quality, génération d’images fixe ×2, Ray Reconstruction avec réflexions et ombres brutes, réflexions complètes, anisotropie 16× et textures complètes, configurés pour un écran ultra-large 32:9 sans bordure (5120×1440 ; résolution du jeu 2560×1440) avec la limite de 30 FPS du jeu. Un écran 32:9 est requis pour le rendu prévu ; les autres écrans l’affichent ajusté avec des bandes. Validation matérielle à venir. |

## Console et mémoire de streaming

| Mémoire vidéo et mémoire | Console | Mémoire de streaming |
| --- | --- | --- |
| 16 Go et 32 Go ou plus | Series X | **Celle du jeu** |
| 12 Go et 32 Go ou plus | Series X | 5 000 Mo |
| 8 Go et 16 Go ou plus | Series S | **Celle du jeu** |
| Moins | Series S | 3 500 Mo |

- Une Radeon RX 6000 ou 7000 demande 16 Go de mémoire vidéo pour la Series X.
- Les cartes de PC portable, les puces graphiques intégrées, les GeForce RTX 20, les Radeon RX 9060 et RX 9070 GRE et les Intel Arc reçoivent la Series S, qu'elles font tourner avec plus de fluidité.
- Sous 10 Go de mémoire vidéo, la Series X dépasse la mémoire de la carte : des textures reviennent de la mémoire du PC à chaque image, et le jeu ralentit. La page du jeu le dit, avec **Passer en Series S**. Sa croix enlève la phrase pour de bon.
- Sans Resizable BAR, la mémoire de streaming et le détail des textures suivent la taille de mémoire vidéo du dessous : 16 Go comptent comme 12, 12 comme 10, 10 comme 8, 8 comme 6. Une carte de 12 Go sans Resizable BAR reçoit 4 000 Mo en Series X.
- La mémoire est celle installée dans le PC, même quand la puce graphique du processeur en retire jusqu'à 3 Go à Windows, comme sur beaucoup de PC portables. Au-delà de 3 Go, c'est ce que Windows peut utiliser qui compte.
- Une mémoire de streaming que vous choisissez reste la vôtre. Celle que pose le lanceur suit son choix à chaque démarrage. Les deux se trouvent dans **Paramètres du jeu** › **Graphismes** › **Mémoire**, pour tous vos jeux.

> [!NOTE]
> Chaque console a ses propres shaders. Ils se préparent la première fois que le jeu passe sur elle ; revenir à l'autre console retrouve les siens prêts.

## Les cartes de 6 Go

GeForce RTX 2060, RTX 3050 6 Go, GTX 1660, Arc A380. Windows laisse au jeu un peu plus de 5 Go de VRAM sur une telle carte, et moins avec un navigateur ouvert. Pour ces cartes, le lanceur pose la console **Series S** et 3 500 Mo de mémoire de streaming, et ses conseils sont plus légers.

- Les nouveaux jeux démarrent tout de même avec **Ultra**, qui garde son profil approuvé et les textures complètes. Choisissez **Series S** pour le profil console sans mise à l'échelle, ou enregistrez votre propre préréglage.
- En jeu, quand la VRAM est pleine, le moteur y garde les cibles de rendu et les structures du ray tracing, et déplace d'abord les textures et les tampons du jeu vers la mémoire vive (RAM).

`COROQ_SIX_GB_CARD=0`, posé avant de démarrer le lanceur, donne à une telle carte les réglages et les règles d'une carte de 8 Go.

## Mode de mise à l'échelle et génération d'images

Les préréglages fournis gardent leurs profils fixes. Pour ses conseils et ses avertissements, le lanceur calcule des valeurs conseillées pour ce PC à partir de la carte et de toute partie mesurée. La base est la cadence sans génération d'images. Le lanceur choisit le mode de mise à l'échelle le plus fin dont la base tient la cible.

1. **Cible.** 45 FPS en Series X, où le jeu tourne à 60, et 30 en Series S. Là où la cadence du jeu est de 30, une base de 28,5 compte comme la tenant.
2. **Modes.** Du plus fin : Qualité, Équilibré, Performance, et DLAA (natif avec FSR) une fois une partie mesurée sur une carte de plus de 8 Go. Seulement les modes qui rendent 720 lignes ou plus : en 1080p, Qualité ou DLAA. Une carte de 6 Go descend jusqu'à 540 lignes : en 1080p, Performance aussi. Jamais Ultra performance.
3. **Choix.** Le mode le plus fin dont la base atteint la cible. Un mode plus fin reste aussi quand sa base fait 30 ou plus et que le mode le plus léger gagnerait moins de 10 %. Sinon, le mode le plus léger permis.
4. **Génération d'images.** ×2 seulement quand une partie a été mesurée, que la base du mode choisi est entre 40 et 45, et que la carte fait le ×2 et a plus de 8 Go. Sinon désactivée, et jamais en Series S.

D'où vient la base :

- **Après une partie sur cette carte** : la base mesurée pendant votre dernière partie, sur 2 minutes ou plus de jeu dans le monde (menus et chargements exclus), sur la console choisie par le lanceur, et avec le ray tracing activé quand il est conseillé. Les autres modes sont déduits de cette mesure.
- **Avant** : une estimation pour la famille de la carte, tirée des résultats de benchmark. Une puce graphique intégrée a sa propre estimation ; pour une carte hors de la liste, l'estimation suit sa VRAM.

Dans les deux cas, la base n'est jamais comptée au-dessus de la cadence du jeu lui-même. Après une partie, la mesure peut mettre à jour les conseils du lanceur pour ce PC.
