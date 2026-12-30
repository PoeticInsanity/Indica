# Graphismes

`Docs / Menu en jeu (F10) / Graphismes`

Quoi changer pour plus de FPS, pour une image plus nette, ou quand la VRAM manque.

**Sur cette page :** [Mise à l'échelle](#mise-à-l-échelle) · [FPS et latence](#fps-et-latence) · [Éclairage](#éclairage) · [Détails](#détails) · [Mise à l'échelle avancée](#mise-à-l-échelle-avancée) · [Génération d'images avancée](#génération-d-images-avancée) · [Ray tracing avancé](#ray-tracing-avancé) · [Les paramètres du jeu lui-même](#les-paramètres-du-jeu-lui-même) · [Régularité des images](#régularité-des-images) · [Mémoire](#mémoire) · [Autres paramètres du jeu](#autres-paramètres-du-jeu)

À droite du titre, deux résolutions : celle du rendu, puis celle envoyée à l'écran, par exemple 1712 × 960 → 2560 × 1440.

La mise à l'échelle, les FPS, l'éclairage et les détails sont sur la page. Tout ce qui suit est dans des volets.

## Mise à l'échelle

| Paramètre | Ce qu'il fait | Choix | Par défaut | S'applique |
| --- | --- | --- | --- | --- |
| **Mise à l'échelle** | Calcule l'image en résolution plus basse, puis l'agrandit : plus de FPS. Désactivé : le jeu fait sa propre mise à l'échelle, à partir de son échelle de rendu ; en Series S, FSR la fait à la place de la console. Seul ce que cette carte prend en charge est proposé ; sur une carte RTX, l'aide dit pourquoi DLSS manque. | Désactivé, DLSS, FSR, XeSS | DLSS si la carte l'a, XeSS sur Intel Arc, sinon FSR | courte pause |
| **Version de FSR** | Affichée avec FSR. Auto : FSR 4 sur les Radeon RX 9000, FSR 3.1 sur les autres cartes. FSR 4 est plus net, mais coûte plus de FPS ; FSR 4 léger en coûte moins. Les GeForce et les Arc n'ont que FSR 4 léger. L'aide donne la version conseillée pour la carte. Une version que la carte ne prend pas en charge est grisée. Sur les cartes autres que les Radeon RX 9000, le jeu utilise FSR 3.1 pendant que les shaders de FSR 4 se préparent. Si le pilote refuse FSR 4, le jeu utilise FSR 3.1 jusqu'à sa fermeture. | Auto, FSR 4, FSR 4 léger, FSR 3.1 | Auto | prochain lancement |
| **Mode de mise à l'échelle** | Fixe la résolution de rendu. Plus bas : plus de FPS, image moins nette. Sans DLSS, DLAA s'appelle AA natif. Un mode qui casse l'image à cette résolution est grisé. | Ultra performance, Performance, Équilibré, Qualité, Ultra qualité, DLAA (natif), Personnalisé | Celui conseillé pour la carte | courte pause |
| **Résolution interne** | Pourcentage de la résolution de sortie, sur chaque côté. Affichée avec **Ultra qualité** et **Personnalisé**. | 33 % à 100 % | 75 % | courte pause |
| **Netteté** | Rend plus nette l'image mise à l'échelle. Avec DLSS : NIS, CAS (plus doux sur les contours marqués, avec moins de halos) ou RCAS (le filtre de FSR). Avec FSR : RCAS ou NIS ; passer de l'un à l'autre attend le prochain lancement. Avec XeSS : NIS. | Désactivé, puis 1 à 10 pour chaque filtre | Désactivé | tout de suite |
| **Échelle de rendu** | Celle du jeu lui-même. Affichée quand **Mise à l'échelle** est désactivée. | 1/2 à 1/1 | celle du jeu | courte pause |
| **Anticrénelage temporel** | Le lissage du jeu lui-même ; 0 le désactive. Affiché quand **Mise à l'échelle** est désactivée : DLSS, FSR et XeSS apportent le leur. | 0, 1, 2 | 1, comme sur console | courte pause |

## FPS et latence

| Paramètre | Ce qu'il fait | Choix | Par défaut | S'applique |
| --- | --- | --- | --- | --- |
| **Limite de FPS** | Les FPS affichés à ne pas dépasser, images générées comprises. Le jeu fixe 30 FPS, comme sur console. | Celle du jeu, 20, 30, 40, 60, 75, 80, 90, 120, 144 FPS, Illimité | Illimité | tout de suite |
| **La limite porte sur** | Ce que compte la limite pendant la génération. FPS affichés : les images générées restent sous la limite. FPS rendus : la limite compte les images rendues, la génération s'y ajoute. | FPS affichés, FPS rendus | FPS affichés | tout de suite |
| **Indica Flow** | Dessine une vraie image de plus entre deux images du jeu : la carte redessine la scène du jeu, elle n'invente pas une image à partir de deux autres. Fonctionne aussi avec la génération d'images (DLSS, FSR, XeSS), quand il y a assez de VRAM ; pas encore avec DLSS sur RTX 20 et 30. Surtout utile quand le processeur limite les FPS ; les commandes peuvent répondre un peu plus tard. Auto : se met en pause là où il ferait perdre des FPS et tant que XeSS génère des images, car avec les deux il n'y a presque aucun FPS de plus et les commandes répondent bien plus tard, et reste désactivé sur une carte de 6 Go, ou quand vos paramètres remplissent une carte de 8, 10 ou 12 Go. Quand une pause se répète, Auto attend plus longtemps avant de réessayer : 16 minutes au plus. Activé : sans ces pauses, sauf si une limite de FPS ou la V-Sync laisse au jeu moins de 28,5 images par seconde. Quand il ne tourne pas, la ligne dit pourquoi. Fonctionne avec toutes les mises à l'échelle et avec DLSS 5. DLSS 5 traite alors aussi les images en plus, ce qui en coûte davantage au jeu lui-même : 25 images à lui par seconde au lieu de 40 sur une RTX 5080 en 1440p avec le ray tracing, pour 49 affichées. Ne fonctionne pas avec Frame Warp, ni avec **Mémoire partagée des surfaces** sur Activé. Avec le ray tracing, il reste désactivé sur les cartes NVIDIA et AMD de 6 ou 11 Go, où il n'a pas encore été essayé. | Auto, Activé, Désactivé | Auto | tout de suite ; prochain lancement pour l'activer si le jeu a démarré sans |
| **Minimum d'images du jeu** | Combien d'images à lui, par seconde, Indica Flow doit laisser au jeu. En dessous pendant deux secondes, il se met en pause, sauf s'il ajoute encore beaucoup d'images : 15 % de plus que le jeu seul, jusqu'à deux sous le minimum. Juste au-dessus, jusqu'à trois de plus, il reste s'il en ajoute 10 %. Il revient là où il en laisserait cinq de plus, ou dès le minimum pour 15 % d'images en plus. Les images de la génération d'images ne comptent pas. Là où le jeu seul est tout aussi lent, il reste. Affiché quand Indica Flow est sur Auto. | 20, 24, 30, 35, 40 par seconde | 24 par seconde | tout de suite |
| **Génération d'images** | Ajoute des images entre celles rendues par le jeu. Garde la faible latence activée : Reflex sur une carte GeForce, celle de Indica sur les autres. Dynamique suit la fréquence de l'écran. | Désactivé, ×2, ×3, ×4, ×5, ×6, ×8, Dynamique | Désactivé | courte pause |
| **Générateur d'images** | Ce qui fabrique ces images. Affiché quand la carte laisse le choix. | DLSS, FSR, XeSS | DLSS si la carte le fait, XeSS sur Intel Arc, sinon FSR | courte pause ; vers XeSS ou depuis XeSS, prochain lancement |
| **Génération automatique** | Suspend la génération quand le jeu tombe sous 30 FPS et la reprend à 40, si la mémoire vidéo le permet. | Désactivé, Activé | Désactivé | tout de suite |
| **NVIDIA Reflex**, **AMD Anti-Lag 2** ou **Intel XeLL** | Réduit la latence entre vos commandes et l'image. La ligne est celle de votre carte. Tant que XeSS génère des images, Intel XeLL s'en charge sur toutes les cartes ; quand c'est FSR, ou DLSS sur RTX 40 et 50, la faible latence de Indica agit, même si la ligne est désactivée, sauf si Anti-Lag 2 ou XeLL est au travail. Elle n'a été mesurée que sur une carte GeForce pour l'instant : pas de chiffre pour AMD ni Intel. Sur une carte GeForce, la faible latence de Indica remplace aussi l'attente de Reflex sans génération d'images, et coûte moins de FPS ; Reflex prend le relais quand la limite de FPS ou l'écran bride le jeu. Boost garde les fréquences du GPU élevées dans les deux cas. | Désactivé, Activé, Boost | Activé avec Reflex, Désactivé avec les deux autres | tout de suite ; la première activation d'Anti-Lag 2 ou de XeLL attend le prochain lancement |

Ce que chaque carte peut ajouter (les lignes nommées ici sont dans [Génération d'images avancée](#génération-d-images-avancée)) :

| Carte | Génération d'images |
| --- | --- |
| RTX 50 | DLSS de ×2 au maximum que permet son pilote, et Dynamique |
| RTX 40 | DLSS ×2, puis ×3 à ×6 avec **Débloquer la génération multiple** |
| RTX 20 et 30 | DLSS jusqu'à ×4 avec **Génération d'images DLSS** |
| Intel Arc | XeSS de ×2 à ×4, selon ce que permet son pilote |
| Toutes les cartes | FSR ×2, et XeSS ×2, ou jusqu'à ×4 avec **XeSS FG ×3 et ×4** |

- Attendez-vous à plus de latence et de défauts d'image quand le jeu tourne à moins de 40 FPS avant la génération, à ×6 ou plus sur une RTX 20, 30 ou 40, et sur une carte de 8 Go ou moins. Le menu prévient quand c'est le cas.
- Quand **Mise à l'échelle** est désactivée, la génération d'images DLSS fait tourner le jeu à la résolution de DLSS Qualité.

## Éclairage

| Paramètre | Ce qu'il fait | Choix | Par défaut | S'applique |
| --- | --- | --- | --- | --- |
| **Ray tracing** | Désactivé : moins de charge GPU. Les ombres du soleil utilisent alors les shadow maps du jeu, et les intérieurs perdent leur éclairage indirect. Verrouillé sur une carte sans DXR 1.1. | Désactivé, Activé | Activé | prochain lancement |
| **Qualité du ray tracing** | Règle ensemble les six premières lignes de [Ray tracing avancé](#ray-tracing-avancé). Mixte quand elles diffèrent. | Faible, Moyenne, Élevée, Ultra | celle du jeu | prochain lancement |
| **DLSS Ray Reconstruction** | Moins de grain dans les ombres et l'éclairage en ray tracing, mais coûte des FPS. Change peu les reflets : pour les améliorer, voyez **Reflets en pleine résolution**, dans [Ray tracing avancé](#ray-tracing-avancé). NVIDIA RTX, avec DLSS. Verrouillé sans ray tracing. | Désactivé, Activé | Désactivé | tout de suite |
| **AMD FSR Ray Regeneration** | Remplace la ligne précédente sur Radeon RX 9000, avec FSR. Expérimental : surveillez le flou et les traînées dans les ombres et les reflets. Verrouillé sans ray tracing. | Désactivé, Activé | Désactivé | tout de suite |
| **Éclairage de repli sans RT** | Une lumière uniforme à l'intérieur, et dehors là où la lumière indirecte du jeu est plus sombre. Désactivé garde seulement celle du jeu. Affiché sans ray tracing. | Désactivé, Activé | Activé | prochain lancement |

## Détails

| Paramètre | Ce qu'il fait | Choix | Par défaut | S'applique |
| --- | --- | --- | --- | --- |
| **Détail des textures** | Chaque niveau en moins libère de la mémoire vidéo tout de suite. Beaucoup des textures les plus proches gardent tout leur détail. | Complet, 1 niveau en moins, 2 niveaux en moins | Complet | tout de suite |
| **Filtrage anisotrope** | Des surfaces plus nettes de biais, pour un peu plus de travail. | Auto, 2×, 4×, 8×, 16× | Auto | tout de suite |
| **Netteté des textures** | Nette : le détail que demande le jeu. Douce : un niveau de moins, et moins de scintillement sur les motifs fins. Désactivé : plus flou ; sans mise à l'échelle, pareil que Douce. | Désactivé, Douce, Nette | Nette | tout de suite |
| **Qualité des ombres** | Règle ensemble **Qualité des ombres du soleil** et **Qualité des ombres locales**. Mixte quand elles diffèrent. | Faible, Moyenne, Élevée, Ultra | celle du jeu | courte pause |
| **Distance d'affichage** | Plus bas : moins de détails au loin, moins de charge processeur. Au-delà de 100 % : plus des deux. | 50 % à 200 % | 100 % | tout de suite |
| **Densité de la foule** | Les piétons. Plus bas : moins de charge processeur en ville. | 20 % à 100 % | 100 % | tout de suite |
| **Densité du trafic** | Les véhicules qui roulent et ceux qui sont garés. Plus bas : moins de charge processeur en ville. | 20 % à 100 % | 100 % | tout de suite |
| **Pluie hors mission** | La pluie tombe de nouveau hors mission quand le temps est humide. Les missions et les cinématiques gardent la leur. | Désactivé, Activé | Activé | tout de suite |

## Mise à l'échelle avancée

Les valeurs par défaut conviennent à presque toutes les cartes. DLSS 5 est à essayer librement, comme le DLSS allégé sur RTX 20 et 30.

| Paramètre | Ce qu'il fait | Choix | Par défaut | S'applique |
| --- | --- | --- | --- | --- |
| **Modèle DLSS** | Affiché avec DLSS. Par défaut : K sur RTX 20 et 30 ; sur RTX 40 et 50, K en DLAA, Qualité et Équilibré, M en Performance, L en Ultra performance. Recommandé : cette table sur toutes les cartes. | Par défaut, Recommandé, J, K, L, M | Par défaut | prochain lancement |
| **DLSS allégé** | RTX 20 et 30, affiché avec DLSS, non officiel. Calcule Ray Reconstruction (modèle F) et les modèles L et M de DLSS en INT8, mieux adapté à ces cartes. Précision reste au plus près de l'image de NVIDIA ; Performance simplifie davantage. Le fichier est livré avec Indica. Sans effet sans Ray Reconstruction ni modèle L ou M de DLSS. L'activer prend effet au prochain lancement. | Désactivé, Précision, Performance | Désactivé | tout de suite |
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
| **Frame Warp** | Expérimental. Affiché quand **Mise à l'échelle** est activée. Rend la caméra plus réactive : chaque image est tournée selon votre dernier mouvement juste avant l'affichage. Ne fonctionne qu'en vue à la première personne ; en pause à la troisième. Avec une RTX 20 ou 30 ou une Intel Arc, la génération d'images utilise alors FSR, en ×2. | Désactivé, Activé | Désactivé | tout de suite |
| **Rotation maximale** | Affichée avec **Frame Warp**. Plus haut, l'image suit des rotations plus rapides, mais les bords se voient davantage. | 1°, 1,5°, 1,9°, 2,5°, 3°, 4° | 1,9° | tout de suite |
| **Bords** | Affichés avec **Frame Warp**. Ce qui remplit le vide laissé par la rotation au bord de l'écran. | Miroir, Étirés | Miroir | tout de suite |
| **Débloquer la génération multiple** | Non officiel, RTX 40. DLSS de ×3 à ×6, sans Dynamique. Activé, MFG Unlocker est chargé à chaque lancement, même sans génération d'images ou à ×2 ; désactivé, il n'est jamais chargé et DLSS s'arrête à ×2. | Désactivé, Activé | Activé | prochain lancement |
| **Génération d'images DLSS** | Non officiel, RTX 20 et 30. DLSS jusqu'à ×4 ; les fichiers viennent avec Indica. Tant qu'elle est activée, FSR ne génère pas d'images. Se coupe d'elle-même si une partie ne démarre pas avec elle. | Désactivé, Activé | Activé | prochain lancement |
| **Version de MFG Unlocker** | Non officiel, RTX 20 à 50. MFG Unlocker, par dashdogy, donne aux RTX 20, 30 et 40 plus d'images DLSS. Auto prend la 1.7.3 sur RTX 40 et la 1.8.1 sur RTX 20 et 30 ; essayez l'autre si la génération d'images pose problème. Après deux démarrages ratés de suite, le réglage revient sur Auto. **Choisir le fichier…**, dans le lanceur, prend une DLL à vous, sur toutes ces cartes ; Votre fichier s'ajoute alors aux choix. Indica ne la vérifie pas, et revient sur Auto au premier plantage du jeu avec elle. Les RTX 50 génèrent plusieurs images d'elles-mêmes : Auto n'y charge rien, et Votre fichier est le seul autre choix. | Auto, 1.7.3, 1.8.1, Votre fichier | Auto | prochain lancement |
| **XeSS FG ×3 et ×4** | Non officiel et expérimental, sur les cartes NVIDIA et AMD. Affichée quand **Générateur d'images** est XeSS. XeSS ajoute alors jusqu'à trois images entre deux images du jeu, au lieu d'une. Si Indica ne reconnaît pas la version de XeSS, il reste à ×2. | Désactivé, Activé | Désactivé | prochain lancement |

> [!NOTE]
> Une ligne non officielle peut cesser de fonctionner après une mise à jour du pilote graphique.

## Ray tracing avancé

Les cinq lignes que **Qualité du ray tracing** règle ensemble, chacune à la valeur du jeu par défaut :

| Paramètre | Choix | S'applique |
| --- | --- | --- |
| **Qualité des structures RT**, **Ombres du soleil (RT)**, **Ombres locales (RT)** | Faible, Moyenne, Élevée, Ultra | prochain lancement |
| **Lumières lointaines (RT)**, **Ombres mobiles (RT)** | Désactivé, Activé | prochain lancement |

Deux d'entre elles ont un plafond, quel que soit votre choix : Indica garde **Ombres du soleil (RT)** sur Faible, et **Ombres locales (RT)** au plus à la valeur du jeu.

Puis, quand **Ray tracing** est activé :

| Paramètre | Ce qu'il fait | Choix | Par défaut | S'applique |
| --- | --- | --- | --- | --- |
| **Qualité des reflets** | Part des rayons calculés pour les reflets. Faible : un sur quatre. Moyenne : davantage sur ce qui est vu de biais. Élevée : tous, sauf sur ce qui vous fait face. Ultra : tous. Celle du jeu est Élevée quand **Qualité de l'éclairage global** est sur Élevée, sinon Moyenne. Maintenue sur Ultra par **Reflets de la Ray Reconstruction** sur Nets. | Faible, Moyenne, Élevée, Ultra | Du jeu | tout de suite |
| **Ombres sous Ray Reconstruction** | Affichées avec DLSS. Quand **DLSS Ray Reconstruction** est activé, il débruite les ombres du soleil, ou du soleil et des lampes, à la place du filtre du jeu. | Du jeu, Soleil, Soleil et lampes | Du jeu | prochain lancement |
| **Reflets de la Ray Reconstruction** | Affichés sur les cartes NVIDIA. Ce que **DLSS Ray Reconstruction** reçoit pour les reflets ; voyez [plus bas](#reflets-de-la-ray-reconstruction). Grisés sans ray tracing, sans DLSS pour la mise à l'échelle, et quand **DLSS Ray Reconstruction** est désactivé. | Du jeu, Retirés, Bruts, Nets | Du jeu | prochain lancement |
| **Filtre de grain des reflets** | Affiché sur les cartes NVIDIA quand **Reflets de la Ray Reconstruction** est sur Nets. Pour les surfaces mates : bien moins de grain sur les sols, un peu moins sur le dessous d'un auvent, contre des reflets plus doux et moins détaillés à ces endroits ; voyez [plus bas](#reflets-de-la-ray-reconstruction). | Désactivé, Activé | Désactivé | tout de suite |
| **Attente après un chargement** | Auto : sur les cartes AMD, le ray tracing attend environ une seconde après un écran de chargement. | Désactivé, Auto | Auto | prochain lancement |
| **Ajustement du débruitage RT** | Règle le débruitage des reflets et de l'éclairage en ray tracing. Désactivé garde celui du jeu. | Désactivé, Auto, Net, Max, Brut | Désactivé | prochain lancement |
| **Éclairage global Ultra** | Laisse l'éclairage global monter en Ultra. Désactivé la limite à Élevée. | Désactivé, Activé | Désactivé | prochain lancement |
| **Lumière indirecte plus stable** | Pour les boutiques et les autres intérieurs : portants, étagères et crochets scintillent bien moins. En échange, une lumière qui change arrive une demi-seconde à une seconde en retard, une voiture ou un passant peut laisser un instant une légère ombre, et la carte graphique prend environ 0,4 ms de plus par image ; voyez [plus bas](#lumière-indirecte-plus-stable). | Désactivé, Activé | Désactivé | prochain lancement |
| **Reflets en pleine résolution** | Calcule les reflets à la résolution de rendu entière ; le jeu les calcule à la moitié. Plus nets, pour quatre fois plus de travail : moins de FPS. | Désactivé, Activé | Désactivé | prochain lancement |

### Reflets de la Ray Reconstruction

Le jeu calcule les reflets à la moitié de la résolution de rendu, puis les lisse avec ses propres filtres. La Ray Reconstruction est faite pour ce travail, et le fait mieux sur ce qui n'a pas encore été filtré.

- **Du jeu** : elle reçoit les reflets tels que le jeu les a filtrés.
- **Retirés** et **Bruts** : les filtres du jeu sont allégés, ou retirés, sur les surfaces solides. Les vitres et l'eau gardent les leurs.
- **Nets** : elle reçoit un rayon par pixel, sans filtre, sur les surfaces solides, les vitres et l'eau. Les reflets sont plus nets, surtout sur l'eau : ce qui se trouve sur la rive garde sa forme dans les vaguelettes.

Nets coûte environ 0,3 ms par image et 72 Mo de mémoire vidéo, mesuré sur une GeForce RTX 4090 en 1440p avec DLSS Qualité.

Tant que Nets est choisi, **Qualité des reflets** est maintenue sur Ultra, et **Reflets en pleine résolution** et **Reflets de l'eau en pleine résolution** sont grisés, puisqu'il fait déjà ce qu'ils font. Vos choix sont gardés, et reviennent avec une autre valeur. Les reflets calculés à partir de l'écran ne couvrent plus le sol : ses propres rayons s'y voient.

Nets a besoin de la Ray Reconstruction. Dans les images où elle ne tourne pas, après un changement de plan par exemple, les filtres du jeu reviennent d'eux-mêmes : les rayons bruts ne restent pas à l'écran. Si la Ray Reconstruction était désactivée au démarrage du jeu, F10 indique que Nets est inactif pour cette partie : relancez le jeu.

**Filtre de grain des reflets** s'occupe de ce que Nets laisse sur les surfaces mates. Là où une surface étale ce qu'elle reflète, un seul rayon par pixel fait du grain, sur un parquet par exemple. Avec le filtre, chaque point d'une telle surface reçoit la moyenne des rayons qui l'entourent, en deux pas, aussi large que la surface les étale elle-même, à douze pixels de rendu au plus, et jamais par-dessus le bord d'une autre surface. Les miroirs et les points de contact avec le sol ne changent pas.

- Ce qu'il apporte : 60 à 73 % de grain en moins, et 58 à 69 % avec **Indica Flow**, filmé à l'arrêt sur deux sols. Il y reste deux à trois fois le grain que laissent les filtres du jeu, et trois à quatre fois avec Indica Flow. Sur le dessous d'un auvent, de jour, c'est 18 % de moins, filmé sans Indica Flow.
- Ce qu'il reste : de petits points blancs là où un sol est usé, et de larges taches pâles, plus faibles que sans le filtre.
- Ce qu'il enlève : les reflets de ces surfaces sont plus doux et perdent un peu de détail fin : les lignes claires le long des joints d'un sol à contre-jour s'affaiblissent.
- Ce qu'il coûte : environ 0,2 ms par image et 6 Mo de mémoire vidéo, mesuré sur une GeForce RTX 4090 en 1440p avec DLSS Qualité.

`COROQ_RR_BEER_AVERAGE=1` active le filtre et `COROQ_RR_BEER_AVERAGE=0` le désactive, quel que soit le paramètre ; la ligne le dit alors.

`COROQ_RR_BEER=1` active Nets et `COROQ_RR_BEER=0` le désactive, quel que soit le paramètre ; la ligne le dit alors, et le journal nomme celui des deux qui a décidé. La méthode est connue ailleurs sous le nom de Ray Reconstruction de Beer : elle vient de Beer, avec le travail de Bionov et de luoshengjin (le fichier `NOTICE` nomme les projets par lesquels elle est passée).

### Lumière indirecte plus stable

Dans une boutique, la lumière que les rayons apportent sur un portant, une étagère ou un crochet change d'une image à l'autre, et l'image scintille. Ce choix garde cette lumière plus longtemps, y compris sur le métal sombre, où le jeu n'en garde presque rien. Il n'a besoin ni de la Ray Reconstruction, ni de **Reflets de la Ray Reconstruction** sur Nets. Aucun préréglage ne l'active.

- Ce qu'il apporte : dans la boutique de surf, à 8 heures du matin, la lumière d'un portant varie de 2,6 à 3,9 % avec lui, et de 14,0 à 15,4 % sans lui. D'une image à la suivante, c'est 0,5 à 1,4 % contre 11,1 à 12,5 %. Mesuré caméra immobile, sur une GeForce RTX 4090 en 1440p avec DLSS Qualité et Nets.
- Ce qu'il enlève : une lumière qui change arrive un peu en retard. Quand une lumière double, les trois quarts du changement prennent 46 à 48 images sur un mur, soit environ 0,8 seconde à 60 FPS, contre 20 ou 21 sans lui, et 39 à 46 images sur du métal sombre, contre 2 au plus. Une lumière devenue huit fois plus forte se voit en 2 ou 3 images. Ces chiffres viennent de scènes fabriquées. Dans le jeu, quand le jour est passé d'un coup à la nuit, les trois quarts du changement de la lumière de la boutique ont pris 0,6 seconde et les neuf dixièmes 0,95, contre 0,04 et 0,18 sans lui ; au retour du jour, 0,3 et 0,5, contre 0,04.
- Ce qu'il laisse derrière : dans une rue, 0,3 à 0,6 seconde après le passage d'une voiture ou d'un passant, une légère ombre de 4,3 % de la lumière en moyenne, contre 1,0 % sans lui. Dans les trois passages lus, elle allait de 2,0 à 6,7 %.
- Ce qu'il coûte : environ 0,4 milliseconde par image. Le programme lui-même prend 0,39 milliseconde contre 0,14, dans la boutique ; en ville de jour, l'image entière a pris 13,33 contre 12,91 à la carte graphique, une partie de chaque.
- Ce qui a été à peine essayé : une caméra qui bouge. Aucune traînée ne s'est vue sur quelques images d'un trajet de nuit. Les autres cartes n'ont pas été essayées.
- Dans un autre projet, un réglage de la même famille a fait scintiller des arbres lointains chez un joueur ; avec le nôtre, ceux d'une rue n'ont pas scintillé, par beau temps, à midi et en fin d'après-midi, sur une RTX 4090.

Quand la carte graphique a été perdue et que le jeu a redémarré, il reste désactivé pour cette partie, et le journal le dit. `COROQ_GI_HOLD=1` l'active et `COROQ_GI_HOLD=0` le désactive, quel que soit le paramètre ; la ligne le dit alors. La règle vient de Beer by Foxhound 0.15.5 (le fichier `NOTICE` le nomme), avec des changements qui sont les nôtres.

## Les paramètres du jeu lui-même

Les volets qui suivent contiennent les paramètres du jeu lui-même. Ce que chacun change sur PC n'est pas vérifié. La valeur par défaut est toujours celle du jeu, comme sur la console ; Suppr, ou Y à la manette, y revient.

Quand une ligne va de Faible à Ultra, ses choix sont Faible, Moyenne, Élevée et Ultra.

### Ombres

| Paramètre | Choix | S'applique |
| --- | --- | --- |
| **Qualité des ombres du soleil**, **Qualité des ombres locales** | Faible à Ultra | courte pause |
| **Ombres du soleil en espace écran** | Désactivé, Faible, Moyenne, Élevée. Petites ombres là où les choses se touchent. Faible : deux fois plus courtes. Élevée : plus longues sur les personnes | tout de suite |
| **Qualité des ombres translucides** | Faible à Ultra | prochain lancement |
| **Ombres translucides teintées** | Désactivé, Activé | tout de suite |
| **Ombres de l'herbe** | Faible à Ultra. Moyenne, Élevée et Ultra donnent la même image | tout de suite |
| **Ombres longues**, **Ombres des particules** | Désactivé, Activé | tout de suite |
| **Ombres douces** | Faible à Ultra | courte pause |
| **Ombres lointaines du soleil** | Désactivé, Moyenne, Élevée. Demande le ray tracing. Ombres du soleil portées par ce qui est à plus de 150 m. Élevée : jusqu'à quatre fois plus de rayons | tout de suite |

### Éclairage et atmosphère

| Paramètre | Choix | S'applique |
| --- | --- | --- |
| **Qualité de l'éclairage** | Faible à Ultra. Moyenne, Élevée et Ultra donnent la même image | prochain lancement |
| **Qualité de la lumière ambiante**, **Éclairage des particules**, **Qualité de l'éclairage global** | Faible à Ultra | prochain lancement |
| **Qualité volumétrique** : règle ensemble la précision du brouillard et l'éclairage volumétrique | Faible à Ultra | prochain lancement |
| **Précision du brouillard**, **Éclairage volumétrique** | Faible à Ultra | prochain lancement |
| **Volumétrie en pleine résolution** | Désactivé, Activé | courte pause |
| **Qualité du cycle jour-nuit** | Faible à Ultra | tout de suite |
| **Diffusion sous la surface** | Faible à Ultra. Douceur de la lumière dans la peau. Faible : de près seulement. Élevée : plus fine. Ultra : de plus loin aussi | prochain lancement |
| **Lumière à travers les surfaces fines** | Faible à Ultra | tout de suite |
| **Occlusion ambiante (SSAO)** | Faible, Moyenne, Élevée. Ombrage doux dans les coins et les creux. Faible : sans le détail des surfaces. Élevée : tous les pixels, et non un sur deux | tout de suite |
| **Résolution des reflets d'objectif** | 0 à 4 ; chaque cran la divise par deux | prochain lancement |

### Textures et streaming

| Paramètre | Choix | S'applique |
| --- | --- | --- |
| **Qualité du streaming des textures** | Faible à Ultra | tout de suite |
| **Améliorations de textures par image** | 1, 2, 5, 10, 20, 40 | tout de suite |
| **Résolution des textures de décor** | 0 à 3. À 0, tatouages et décalcomanies restent en pleine résolution ; chaque cran la divise par deux, jusqu'à 1/8 | courte pause |
| **Limite des textures des personnages**, **Limite des textures des véhicules**, **Limite des textures des armes** | Faible à Ultra | tout de suite |
| **Limite des textures des accessoires** | Faible à Ultra | prochain lancement |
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
| **Distance de détail des objets** | 0,25 à 4 | tout de suite |
| **Distance de détail de l'herbe** | 50 % à 200 % | tout de suite |
| **Taille des petits objets cachés** | 0 à 4 ; plus haut, plus de petits objets sont omis | tout de suite |
| **Tessellation** | Faible à Ultra | prochain lancement |
| **Qualité des imposteurs**, **Qualité des décalcomanies**, **Relief des surfaces** | Faible à Ultra | tout de suite |
| **Qualité des surfaces profondes** | Faible à Ultra | courte pause |
| **Biais de détail des véhicules** | -1 à 1 | tout de suite |
| **Véhicules très détaillés** | 0 à 8 | prochain lancement |
| **Modèles de dégâts** | Désactivé, Activé | tout de suite |
| **Qualité des particules** | Faible à Ultra. Élevée et Ultra donnent la même image | prochain lancement |

### Eau et reflets

| Paramètre | Choix | S'applique |
| --- | --- | --- |
| **Qualité de l'eau** : règle ensemble la simulation de l'eau, les vagues et la tessellation de l'eau | Faible à Ultra | prochain lancement |
| **Simulation de l'eau**, **Simulation des vagues**, **Tessellation de l'eau** | Faible à Ultra | prochain lancement |
| **Éclairage de l'eau** | Faible, Moyenne, Élevée. Lumière vue dans l'eau. Faible : un quart de la résolution de rendu. Moyenne : la moitié. Élevée : pleine résolution | courte pause |
| **Reflets de l'eau en pleine résolution** | Désactivé, Activé. Plus nets, mais quatre fois plus de rayons sur l'eau : moins de FPS. Désactivé : la moitié de la résolution de rendu. Grisé sans ray tracing, et quand **Reflets en pleine résolution** est activé ou **Reflets de la Ray Reconstruction** sur Nets : ils le font déjà | prochain lancement |
| **Reflets SSR sur l'eau** | Désactivé, Activé ; grisé sans ray tracing | tout de suite |
| **Qualité des miroirs** | Faible à Ultra | prochain lancement |

### Végétation et cheveux

| Paramètre | Choix | S'applique |
| --- | --- | --- |
| **Qualité des arbres** | Faible à Ultra | tout de suite |
| **Distance des arbres** | 100, 150, 200, 300, 400 %. Propre à Indica et expérimental : jusqu'où arbres et buissons gardent tout leur détail. 100 % est la distance prévue par le jeu ; plus haut coûte plus | prochain lancement |
| **Tessellation des arbres** | Désactivé, Activé | tout de suite |
| **Qualité de la fourrure**, **Qualité de simulation des cheveux** | Faible à Ultra | tout de suite |
| **Budget mémoire des cheveux** | Faible à Ultra | prochain lancement |

### Fonctions du moteur

| Paramètre | Choix | S'applique |
| --- | --- | --- |
| **Calcul asynchrone** | Désactivé, Activé | prochain lancement |
| **Variable rate shading (VRS)** | Désactivé, Activé. Calcule presque tout le décor à la moitié de sa définition : une image un peu moins nette. Gain faible ou nul, selon la carte. Grisé si la carte ne sait pas le faire (GeForce avant les RTX 20 et GTX 16, Radeon avant les RX 6000) | prochain lancement |
| **Files de transfert** | Désactivé, Activé | prochain lancement |
| **MSAA de la carte** | Grisé : le jeu ne lit jamais ce réglage, et il ne change encore rien | |

## Régularité des images

| Paramètre | Ce qu'il fait | Choix | Par défaut | S'applique |
| --- | --- | --- | --- | --- |
| **Intervalle de synchro** | Utilisé seulement si les FPS du jeu sont à 0. | 1, 2, 3, 4 | celui du jeu | courte pause |
| **Limite de FPS en arrière-plan** | Tant que la fenêtre du jeu n'est pas au premier plan. | Désactivé, 30 FPS, 60 FPS | Désactivé | tout de suite |
| **Limite de FPS pour le VRR** | Limite les FPS juste sous la fréquence de l'écran, comme G-SYNC et FreeSync le demandent : 138 FPS à 144 Hz. Une **Limite de FPS** plus basse reste appliquée. | Désactivé, Activé | Désactivé | tout de suite |

## Mémoire

Ce volet porte la mention **Pour l'assistance** : n'y touchez que si l'assistance vous le demande.

| Paramètre | Ce qu'il fait | Choix | Par défaut | S'applique |
| --- | --- | --- | --- | --- |
| **Limite de VRAM** | Le jeu voit une carte avec cette VRAM. Il peut disposer de moins que cette limite. | Auto, ou de 4 Go à la taille de votre carte | Auto | prochain lancement |
| **Mémoire partagée des surfaces** | Fait partager leur mémoire vidéo aux surfaces de rendu. En prend en général plus et peut laisser des [points orange la nuit](troubleshooting.fr.md#des-points-orange-la-nuit). Laissez Auto, qui ne la partage pas. | Désactivé, Activé, Auto | Auto | prochain lancement |
| **Budget de textures** | Adaptatif : réduit seulement quand une carte de moins de 10 Go manque de VRAM. Auto : réduit dès le départ sur ces cartes. Réduit : un tiers de la VRAM sur toutes les cartes, textures moins détaillées. | Adaptatif, Réduit, Auto | Adaptatif | prochain lancement |

Si la carte se remplit, commencez par **Détail des textures** : voir [La carte graphique se remplit](troubleshooting.fr.md#la-carte-graphique-se-remplit).

## Autres paramètres du jeu

Un paramètre du jeu qu'aucune autre ligne ne nomme arrive dans ce dernier volet. Il n'apparaît que s'il y en a un.
