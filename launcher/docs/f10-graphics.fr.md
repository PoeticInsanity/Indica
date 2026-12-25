# Graphismes

`Docs / Menu en jeu (F10) / Graphismes`

Quoi changer pour plus de FPS, pour une image plus nette, ou quand la VRAM manque.

**Sur cette page :** [Mise à l'échelle](#mise-à-l-échelle) · [FPS et latence](#fps-et-latence) · [Éclairage](#éclairage) · [Détails](#détails) · [Mise à l'échelle avancée](#mise-à-l-échelle-avancée) · [Génération d'images avancée](#génération-d-images-avancée) · [Ray tracing avancé](#ray-tracing-avancé) · [Les paramètres du jeu lui-même](#les-paramètres-du-jeu-lui-même) · [Régularité des images](#régularité-des-images) · [Mémoire](#mémoire) · [Autres paramètres du jeu](#autres-paramètres-du-jeu)

À droite du titre, deux résolutions : celle du rendu, puis celle envoyée à l'écran, par exemple 1707 × 960 → 2560 × 1440.

La mise à l'échelle, les FPS, l'éclairage et les détails sont sur la page. Tout ce qui suit est dans des volets.

## Mise à l'échelle

| Paramètre | Ce qu'il fait | Choix | Par défaut | S'applique |
| --- | --- | --- | --- | --- |
| **Mise à l'échelle** | Calcule l'image en résolution plus basse, puis l'agrandit : plus de FPS. Désactivé : le jeu fait sa propre mise à l'échelle, à partir de son échelle de rendu ; en Series S, FSR la fait à la place de la console. Seul ce que cette carte prend en charge est proposé ; sur une carte RTX, l'aide dit pourquoi DLSS manque. | Désactivé, DLSS, FSR, XeSS | DLSS si la carte l'a, XeSS sur Intel Arc, sinon FSR | courte pause |
| **Version de FSR** | Affichée avec FSR. Auto : FSR 4 sur les Radeon RX 9000, FSR 3.1 sur les autres cartes. FSR 4 est plus net, mais coûte plus de FPS ; FSR 4 léger en coûte moins. Les GeForce et les Arc n'ont que FSR 4 léger. L'aide donne la version conseillée pour la carte. Une version que la carte ne prend pas en charge est grisée. Sur les cartes autres que les Radeon RX 9000, le jeu utilise FSR 3.1 pendant que les shaders de FSR 4 se préparent. Si le pilote refuse FSR 4, le jeu utilise FSR 3.1 jusqu'à sa fermeture. | Auto, FSR 4, FSR 4 léger, FSR 3.1 | Auto | prochain lancement |
| **Mode de mise à l'échelle** | Fixe la résolution de rendu. Plus bas : plus de FPS, image moins nette. Sans DLSS, DLAA s'appelle AA natif. Un mode qui casse l'image à cette résolution est grisé. | Ultra performance, Performance, Équilibré, Qualité, Ultra qualité, DLAA (natif), Personnalisé | Celui conseillé pour la carte | courte pause |
| **Résolution interne** | Pourcentage de la résolution de sortie, sur chaque côté. Affichée avec **Ultra qualité** et **Personnalisé**. | 33 % à 100 % | 75 % | courte pause |
| **Netteté** | Rend plus nette l'image mise à l'échelle. Avec DLSS : NIS ou CAS, plus doux sur les contours marqués, avec moins de halos. Avec FSR : RCAS ou NIS ; passer de l'un à l'autre attend le prochain lancement. Avec XeSS : NIS. | Désactivé, puis 1 à 10 pour chaque filtre | Désactivé | tout de suite |
| **Échelle de rendu** | Celle du jeu lui-même. Affichée quand **Mise à l'échelle** est désactivée. | 1/2 à 1/1 | celle du jeu | courte pause |
| **Anticrénelage temporel** | Le lissage du jeu lui-même ; 0 le désactive. Affiché quand **Mise à l'échelle** est désactivée : DLSS, FSR et XeSS apportent le leur. | 0, 1, 2 | 1, comme sur console | courte pause |

## FPS et latence

| Paramètre | Ce qu'il fait | Choix | Par défaut | S'applique |
| --- | --- | --- | --- | --- |
| **Limite de FPS** | Les FPS affichés à ne pas dépasser, images générées comprises. Le jeu fixe 30 FPS, comme sur console. | Celle du jeu, 20, 30, 40, 60, 75, 90, 120, 144 FPS, Illimité | Illimité | tout de suite |
| **La limite porte sur** | Ce que compte la limite pendant la génération. FPS affichés : les images générées restent sous la limite. FPS rendus : la limite compte les images rendues, la génération s'y ajoute. | FPS affichés, FPS rendus | FPS affichés | tout de suite |
| **Génération d'images** | Ajoute des images entre celles rendues par le jeu. Garde la faible latence activée : Reflex sur une carte GeForce, celle de Indica sur les autres. Dynamique suit la fréquence de l'écran. | Désactivé, ×2, ×3, ×4, ×5, ×6, ×8, Dynamique | Désactivé | courte pause |
| **Générateur d'images** | Ce qui fabrique ces images. Affiché quand la carte laisse le choix. | DLSS, FSR, XeSS | DLSS si la carte le fait, XeSS sur Intel Arc, sinon FSR | courte pause ; vers XeSS ou depuis XeSS, prochain lancement |
| **Génération automatique** | Suspend la génération quand le jeu tombe sous 30 FPS et la reprend à 40, si la mémoire vidéo le permet. | Désactivé, Activé | Désactivé | tout de suite |
| **NVIDIA Reflex**, **AMD Anti-Lag 2** ou **Intel XeLL** | Réduit la latence entre vos commandes et l'image. La ligne est celle de votre carte. Tant que XeSS génère des images, Intel XeLL s'en charge sur toutes les cartes ; quand c'est FSR, ou DLSS sur RTX 40 et 50, la faible latence de Indica agit, même si la ligne est désactivée, sauf si Anti-Lag 2 ou XeLL est au travail. Elle n'a été mesurée que sur une carte GeForce pour l'instant : pas de chiffre pour AMD ni Intel. Sur une carte GeForce, la faible latence de Indica remplace aussi l'attente de Reflex sans génération d'images, et coûte moins de FPS ; Reflex prend le relais quand la limite de FPS ou l'écran bride le jeu. Boost garde les fréquences du GPU élevées dans les deux cas. | Désactivé, Activé, Boost | Activé avec Reflex, Désactivé avec les deux autres | tout de suite ; la première activation d'Anti-Lag 2 ou de XeLL attend le prochain lancement |

Ce que chaque carte peut ajouter (les deux lignes nommées ici sont dans [Génération d'images avancée](#génération-d-images-avancée)) :

| Carte | Génération d'images |
| --- | --- |
| RTX 50 | DLSS de ×2 au maximum que permet son pilote, et Dynamique |
| RTX 40 | DLSS ×2, puis ×3 à ×6 avec **Débloquer la génération multiple** |
| RTX 20 et 30 | DLSS jusqu'à ×4 avec **Génération d'images DLSS** |
| Intel Arc | XeSS de ×2 à ×4, selon ce que permet son pilote |
| Toutes les cartes | FSR ×2, et XeSS ×2 |

- Attendez-vous à plus de latence et de défauts d'image quand le jeu tourne à moins de 40 FPS avant la génération, à ×6 ou plus sur une RTX 20, 30 ou 40, et sur une carte de 8 Go ou moins. Le menu prévient quand c'est le cas.
- Quand **Mise à l'échelle** est désactivée, la génération d'images DLSS fait tourner le jeu à la résolution de DLSS Qualité.
- Sur une Radeon RX 9000, le pilote AMD (26.10.1 ou plus récent) peut gérer lui-même la régularité des images de FSR, quand le jeu démarre avec la génération d'images activée et **Frame Warp** désactivé : en plein écran, avec un rafraîchissement variable (VRR) et **Autoriser le tearing** activés. C'est le pilote qui décide, et il n'indique pas s'il le fait.

## Éclairage

| Paramètre | Ce qu'il fait | Choix | Par défaut | S'applique |
| --- | --- | --- | --- | --- |
| **Ray tracing** | Désactivé : moins de charge GPU. Les ombres du soleil utilisent alors les shadow maps du jeu, et les intérieurs perdent leur éclairage indirect. Verrouillé sur une carte sans DXR 1.1. | Désactivé, Activé | Activé | prochain lancement |
| **Qualité du ray tracing** | Règle ensemble les six premières lignes de [Ray tracing avancé](#ray-tracing-avancé). Mixte quand elles diffèrent. | Faible, Moyenne, Élevée, Ultra | celle du jeu | prochain lancement |
| **DLSS Ray Reconstruction** | Moins de grain dans les ombres et l'éclairage en ray tracing, mais coûte des FPS. NVIDIA RTX, avec DLSS. Verrouillé sans ray tracing. | Désactivé, Activé | Désactivé | tout de suite |
| **AMD FSR Ray Regeneration** | Remplace la ligne précédente sur Radeon RX 9000, avec FSR. Expérimental : surveillez le flou et les traînées dans les ombres et les reflets. Verrouillé sans ray tracing. | Désactivé, Activé | Désactivé | tout de suite |
| **Éclairage de repli sans RT** | Une lumière uniforme à l'intérieur, et dehors là où la lumière indirecte du jeu est plus sombre. Désactivé garde seulement celle du jeu. Affiché sans ray tracing. | Désactivé, Activé | Activé | prochain lancement |

## Détails

| Paramètre | Ce qu'il fait | Choix | Par défaut | S'applique |
| --- | --- | --- | --- | --- |
| **Détail des textures** | Chaque niveau en moins libère de la mémoire vidéo tout de suite. | Complet, 1 niveau en moins, 2 niveaux en moins | Complet | tout de suite |
| **Filtrage anisotrope** | Des surfaces plus nettes de biais, pour un peu plus de travail. | Auto, 2×, 4×, 8×, 16× | Auto | tout de suite |
| **Netteté des textures** | Nette : le détail que demande le jeu. Douce : un niveau de moins, et moins de scintillement sur les motifs fins. Désactivé : plus flou ; sans mise à l'échelle, pareil que Douce. | Désactivé, Douce, Nette | Nette | tout de suite |
| **Qualité des ombres** | Règle ensemble **Qualité des ombres du soleil** et **Qualité des ombres locales**. Mixte quand elles diffèrent. | Faible, Moyenne, Élevée, Ultra | celle du jeu | courte pause |
| **Distance d'affichage** | Plus bas : moins de détails au loin, moins de charge processeur. Au-delà de 100 % : plus des deux. | 50 % à 200 % | 100 % | tout de suite |
| **Densité de la foule** | Les piétons. Plus bas : moins de charge processeur en ville. | 20 % à 100 % | 100 % | tout de suite |
| **Densité du trafic** | Les véhicules qui roulent et ceux qui sont garés. Plus bas : moins de charge processeur en ville. | 20 % à 100 % | 100 % | tout de suite |
| **Pluie hors mission** | La pluie tombe de nouveau hors mission quand le temps est humide. Les missions et les cinématiques gardent la leur. | Désactivé, Activé | Activé | tout de suite |

## Mise à l'échelle avancée

Les valeurs par défaut des deux premières lignes conviennent à presque toutes les cartes. DLSS 5, lui, est à essayer librement.

| Paramètre | Ce qu'il fait | Choix | Par défaut | S'applique |
| --- | --- | --- | --- | --- |
| **Modèle DLSS** | Affiché avec DLSS. Par défaut : K sur RTX 20 et 30 ; sur RTX 40 et 50, K en DLAA, Qualité et Équilibré, M en Performance, L en Ultra performance. Recommandé : cette table sur toutes les cartes. | Par défaut, Recommandé, J, K, L, M | Par défaut | prochain lancement |
| **Taille de rendu sur une grille de 16 pixels** | Arrondit les tailles de rendu mises à l'échelle à des tuiles entières de 16 pixels. Désactivé garde la taille exacte. | Désactivé, Activé | Activé | prochain lancement |
| **DLSS 5** | Expérimental, RTX 40 et 50. Rendu neuronal sur l'image finale, avant la génération d'images. Auto réduit sa résolution quand le GPU ne suit plus, jamais sous 50 %. Son fichier est livré avec Indica : rien à télécharger. Non officiel sur RTX 40 : NVIDIA ne le propose pas encore sur ces cartes, et l'activer prend effet au prochain lancement. | Désactivé, Auto, Activé | Désactivé | tout de suite |

Tant que **DLSS 5** est sur Auto ou Activé, ses propres lignes suivent :

| Paramètre | Ce qu'il fait | Choix | Par défaut | S'applique |
| --- | --- | --- | --- | --- |
| **Résolution de DLSS 5** | La résolution à laquelle DLSS 5 travaille. Elle décide de l'essentiel du coût pour le GPU : 50 % fait un quart des pixels. En Auto, la plus haute utilisée. | 25, 50, 75, 100 % | 100 % | tout de suite |
| **Passes de DLSS 5** | Nombre de fois où le modèle traite chaque image. Chaque passe coûte à peu près autant que la première. Une carte de 8 Go n'en fait qu'une. | 1, 2, 3 | 1 | tout de suite |
| **Force de DLSS 5** | La part de l'image neuronale mélangée à celle du jeu. Plus bas garde davantage de l'éclairage d'origine, au même coût pour le GPU. | 20, 40, 60, 80, 100 % | 100 % | tout de suite |
| **Style de DLSS 5** | Naturel reste le plus proche de la lumière et des ombres du jeu. | Naturel, Standard, Cinématique | Naturel | tout de suite |
| **Détail local de DLSS 5** | Sa force sur les structures fines. | Par défaut, 0 à 200 % | Par défaut | tout de suite |
| **Tonalité locale de DLSS 5** | Sa force sur la luminosité et le contraste locaux. | Par défaut, 0 à 200 % | Par défaut | tout de suite |
| **Visages avec DLSS 5** | Sa force sur la peau des personnages, avec le masque automatique. | Par défaut, 0 à 200 % | Par défaut | tout de suite |
| **Intensité du modèle DLSS 5** | À quel point le modèle lui-même retravaille l'image, avant le mélange. | Par défaut, 0 à 200 % | Par défaut, celle du modèle | tout de suite |
| **Préréglage du modèle DLSS 5** | Auto laisse le choix au modèle. B devrait être le plus léger : comparez le temps GPU. | Auto, A, B | Auto | tout de suite |
| **Masque automatique de DLSS 5** | Laisse le modèle trouver lui-même les visages et la peau. | Désactivé, Activé | Activé | tout de suite |

## Génération d'images avancée

| Paramètre | Ce qu'il fait | Choix | Par défaut | S'applique |
| --- | --- | --- | --- | --- |
| **Pause dans les menus du jeu** | Arrête la génération d'images tant qu'un menu du jeu est ouvert. | Désactivé, Activé | Activé | prochain lancement |
| **Frame Warp** | Expérimental. Affiché quand **Mise à l'échelle** est activée. Rend la caméra plus réactive : chaque image est tournée selon votre dernier mouvement juste avant l'affichage. Avec une RTX 20 ou 30 ou une Intel Arc, la génération d'images utilise alors FSR, en ×2. | Désactivé, Activé | Désactivé | tout de suite |
| **Rotation maximale** | Affichée avec **Frame Warp**. Plus haut, l'image suit des rotations plus rapides, mais les bords se voient davantage. | 1°, 1,5°, 1,9°, 2,5°, 3°, 4° | 1,9° | tout de suite |
| **Bords** | Affichés avec **Frame Warp**. Ce qui remplit le vide laissé par la rotation au bord de l'écran. | Miroir, Étirés | Miroir | tout de suite |
| **Débloquer la génération multiple** | Non officiel, RTX 40. DLSS de ×3 à ×6, sans Dynamique. | Désactivé, Activé | Activé | prochain lancement |
| **Génération d'images DLSS** | Non officiel, RTX 20 et 30. DLSS jusqu'à ×4 ; les fichiers viennent avec Indica. Tant qu'elle est activée, FSR ne génère pas d'images. Se coupe d'elle-même si une partie ne démarre pas avec elle. | Désactivé, Activé | Activé | prochain lancement |

> [!NOTE]
> Une ligne non officielle peut cesser de fonctionner après une mise à jour du pilote graphique.

## Ray tracing avancé

Les six lignes que **Qualité du ray tracing** règle ensemble, chacune à la valeur du jeu par défaut :

| Paramètre | Choix | S'applique |
| --- | --- | --- |
| **Qualité des reflets**, **Qualité des structures RT**, **Ombres du soleil (RT)**, **Ombres locales (RT)** | Faible, Moyenne, Élevée, Ultra | prochain lancement |
| **Lumières lointaines (RT)**, **Ombres mobiles (RT)** | Désactivé, Activé | prochain lancement |

Deux d'entre elles ont un plafond, quel que soit votre choix : Indica garde **Ombres du soleil (RT)** sur Faible, et **Ombres locales (RT)** au plus à la valeur du jeu.

Puis, quand **Ray tracing** est activé :

| Paramètre | Ce qu'il fait | Choix | Par défaut | S'applique |
| --- | --- | --- | --- | --- |
| **Ombres sous Ray Reconstruction** | Affichées avec DLSS. Quand **DLSS Ray Reconstruction** est activé, il débruite les ombres du soleil, ou du soleil et des lampes, à la place du filtre du jeu. | Du jeu, Soleil, Soleil et lampes | Du jeu | prochain lancement |
| **Attente après un chargement** | Auto : sur les cartes AMD, le ray tracing attend environ une seconde après un écran de chargement. | Désactivé, Auto | Auto | prochain lancement |
| **Ajustement du débruitage RT** | Règle le débruitage des reflets et de l'éclairage en ray tracing. Désactivé garde celui du jeu. | Désactivé, Auto, Net, Max, Brut | Désactivé | prochain lancement |
| **Éclairage global Ultra** | Laisse l'éclairage global monter en Ultra. Désactivé la limite à Élevée. | Désactivé, Activé | Désactivé | prochain lancement |
| **Reflets en pleine résolution** | Calcule les reflets à la résolution de rendu entière ; le jeu les calcule à la moitié. Plus nets, pour quatre fois plus de travail : moins de FPS. | Désactivé, Activé | Désactivé | prochain lancement |

## Les paramètres du jeu lui-même

Les volets qui suivent contiennent les paramètres du jeu lui-même. Ce que chacun change sur PC n'est pas vérifié. La valeur par défaut est toujours celle du jeu, comme sur la console ; Suppr, ou Y à la manette, y revient.

Quand une ligne va de Faible à Ultra, ses choix sont Faible, Moyenne, Élevée et Ultra.

### Ombres

| Paramètre | Choix | S'applique |
| --- | --- | --- |
| **Qualité des ombres du soleil**, **Qualité des ombres locales** | Faible à Ultra | courte pause |
| **Ombres du soleil en espace écran** | 0 à 3 | tout de suite |
| **Qualité des ombres translucides** | Faible à Ultra | tout de suite |
| **Ombres translucides teintées** | Désactivé, Activé | tout de suite |
| **Ombres de l'herbe** | Faible à Ultra | tout de suite |
| **Ombres longues**, **Ombres des particules** | Désactivé, Activé | tout de suite |
| **Ombres douces** | Faible à Ultra | courte pause |
| **Ombres du relief** | 0 à 3 | tout de suite |

### Éclairage et atmosphère

| Paramètre | Choix | S'applique |
| --- | --- | --- |
| **Qualité de l'éclairage**, **Qualité de l'éclairage global**, **Qualité volumétrique**, **Éclairage volumétrique** | Faible à Ultra | prochain lancement |
| **Volumétrie en pleine résolution** | Désactivé, Activé | courte pause |
| **Qualité du cycle jour-nuit** | Faible à Ultra | tout de suite |
| **Diffusion sous la surface** | Faible à Ultra | prochain lancement |
| **Lumière à travers les surfaces fines** | Faible à Ultra | tout de suite |
| **Échantillons en espace écran** | 1, 2, 4, 8 | tout de suite |
| **Résolution des reflets d'objectif** | 0 à 4 ; chaque cran la divise par deux | tout de suite |

### Textures et streaming

| Paramètre | Choix | S'applique |
| --- | --- | --- |
| **Qualité du streaming des textures** | Faible à Ultra | tout de suite |
| **Améliorations de textures par image** | 1, 2, 5, 10, 20, 40 | tout de suite |
| **Résolution des textures de décor** | 0 à 3. À 0, tatouages et décalcomanies restent en pleine résolution ; chaque cran la divise par deux, jusqu'à 1/8 | courte pause |
| **Limite des textures des personnages**, **Limite des textures des accessoires**, **Limite des textures des véhicules**, **Limite des textures des armes** | Faible à Ultra | tout de suite |
| **Distance des textures, toutes** | 0,25 à 4 | tout de suite |

Dans ce volet, **Distance des textures par catégorie** règle la même distance pour une seule sorte d'éléments à la fois, tout de suite :

| Paramètre | Choix |
| --- | --- |
| **Distance des textures, mat. élevés** | 0,0625 à 1 |
| **Distance des textures, mat. moyens** | 0,125 à 2 |
| **Distance des textures, mat. bas**, **Distance des textures, bâtiments**, **Distance des textures, objets**, **Distance des textures, modèles HD**, **Distance des textures, HD isolés** | 0,25 à 4 |
| **Distance des textures, lointains** | 0,5 à 8 |
| **Distance des textures, très loin 1** | 1 à 16 |
| **Distance des textures, très loin 2** | 2 à 32 |
| **Distance des textures, très loin 3** | 4 à 64 |
| **Distance des textures, très loin 4** | 8 à 128 |

### Détails et distances

| Paramètre | Choix | S'applique |
| --- | --- | --- |
| **Distance de détail des objets**, **Distance de détail de l'herbe** | 0,25 à 4 | tout de suite |
| **Taille des petits objets cachés** | 0 à 4 ; plus haut, plus de petits objets sont omis | tout de suite |
| **Tessellation** | Faible à Ultra | prochain lancement |
| **Qualité de l'occlusion par parallaxe**, **Qualité des imposteurs**, **Qualité des décalcomanies** | Faible à Ultra | tout de suite |
| **Qualité des surfaces profondes** | Faible à Ultra | courte pause |
| **Biais de détail des véhicules** | -1 à 1 | tout de suite |
| **Véhicules très détaillés** | 0 à 8 | tout de suite |
| **Modèles de dégâts** | Désactivé, Activé | tout de suite |
| **Qualité des particules** | Faible à Ultra | prochain lancement |

### Eau et reflets

| Paramètre | Choix | S'applique |
| --- | --- | --- |
| **Qualité de l'eau**, **Éclairage de l'eau**, **Simulation de l'eau**, **Simulation des vagues**, **Tessellation de l'eau** | Faible à Ultra | prochain lancement |
| **Largeur du reflet de l'eau** | 256 à 2048 | tout de suite |
| **Hauteur du reflet de l'eau** | 128 à 1024 | tout de suite |
| **Reflets SSR sur l'eau** | Désactivé, Activé | tout de suite |
| **Qualité des miroirs** | Faible à Ultra | prochain lancement |

### Végétation et cheveux

| Paramètre | Choix | S'applique |
| --- | --- | --- |
| **Qualité des arbres** | Faible à Ultra | tout de suite |
| **Distance des arbres** | 100, 150, 200, 300, 400 %. Propre à Indica et expérimental : jusqu'où arbres et buissons gardent tout leur détail. 100 % est la distance prévue par le jeu ; plus haut coûte plus | prochain lancement |
| **Tessellation des arbres** | Désactivé, Activé | tout de suite |
| **Qualité de la fourrure**, **Budget mémoire des cheveux**, **Qualité de simulation des cheveux** | Faible à Ultra | tout de suite |

### Fonctions du moteur

| Paramètre | Choix | S'applique |
| --- | --- | --- |
| **Calcul asynchrone**, **Files de transfert**, **Variable rate shading (VRS)**, **MSAA de la carte** | Désactivé, Activé | tout de suite |

## Régularité des images

| Paramètre | Ce qu'il fait | Choix | Par défaut | S'applique |
| --- | --- | --- | --- | --- |
| **Intervalle de synchro** | Utilisé seulement si les FPS du jeu sont à 0. | 1, 2, 3, 4 | celui du jeu | courte pause |
| **Limite de FPS en arrière-plan** | Tant que la fenêtre du jeu n'est pas au premier plan. | Désactivé, 30 FPS, 60 FPS | Désactivé | tout de suite |
| **Limite de FPS pour le VRR** | Limite les FPS juste sous la fréquence de l'écran, comme G-SYNC et FreeSync le demandent : 138 FPS à 144 Hz. Remplace **Limite de FPS**. | Désactivé, Activé | Désactivé | tout de suite |

## Mémoire

Ce volet porte la mention **Pour l'assistance** : n'y touchez que si l'assistance vous le demande.

| Paramètre | Ce qu'il fait | Choix | Par défaut | S'applique |
| --- | --- | --- | --- | --- |
| **Limite de VRAM** | Le jeu voit une carte avec cette VRAM. Il peut disposer de moins que cette limite. | Auto, ou de 4 Go à la taille de votre carte | Auto | prochain lancement |
| **Mémoire partagée des surfaces** | Économise de la mémoire vidéo en la faisant partager entre surfaces de rendu ; peut laisser des [points orange la nuit](troubleshooting.fr.md#des-points-orange-la-nuit). Inutile avec 16 Go ou plus. | Désactivé, Activé, Auto | Auto | prochain lancement |
| **Budget de textures** | Adaptatif : réduit seulement quand une carte de moins de 10 Go manque de VRAM. Auto : réduit dès le départ sur ces cartes. Réduit : un tiers de la VRAM sur toutes les cartes, textures moins détaillées. | Adaptatif, Réduit, Auto | Adaptatif | prochain lancement |

Si la carte se remplit, commencez par **Détail des textures** : voir [La carte graphique se remplit](troubleshooting.fr.md#la-carte-graphique-se-remplit).

## Autres paramètres du jeu

Un paramètre du jeu qu'aucune autre ligne ne nomme arrive dans ce dernier volet. Il n'apparaît que s'il y en a un.
