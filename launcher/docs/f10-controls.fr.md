# Commandes

`Docs / Menu en jeu (F10) / Commandes`

Le clavier, la souris, la manette, et la conduite de chaque véhicule.

**Sur cette page :** [L'essentiel](#lessentiel) · [Touches du clavier](#touches-du-clavier) · [Souris](#souris) · [Véhicules et direction](#véhicules-et-direction) · [Sticks](#sticks) · [DualSense et voyants](#dualsense-et-voyants) · [Boutons de la manette](#boutons-de-la-manette)

## L'essentiel

| Paramètre | Ce qu'il fait | Choix | Par défaut | S'applique |
| --- | --- | --- | --- | --- |
| **Disposition des touches** | Jeu d'action : ZQSD, la souris pour la caméra et la visée, Espace pour sauter ; elle active la souris. Personnalisée s'affiche quand vos touches ne suivent ni l'une ni l'autre. | Classique, Jeu d'action | Jeu d'action | tout de suite |
| **Sensibilité de la souris** | De combien la caméra tourne pour un même mouvement. | 0,25× à 6× | 1× | tout de suite |
| **Inverser l'axe vertical de la souris** | La souris vers le haut regarde vers le bas. | Désactivé, Activé | Désactivé | tout de suite |
| **Caméra du véhicule** | Avec la souris. Auto garde votre vue tant que la souris bouge, puis la ramène derrière le véhicule après 3 s d'immobilité. Libre la garde. Comme sur console la ramène aussitôt. Une manette la ramène toujours. | Auto, Libre, Comme sur console | Auto | tout de suite |
| **Ouvrir F10 à la manette** | Auto : la touche PS sur DualSense et DualShock 4, Affichage + Menu sur les autres. PS / Home sur une manette Xbox peut aussi ouvrir la Game Bar. | Désactivé, Auto, Touche PS / Home, Affichage + Menu | Auto | tout de suite |
| **Pictogrammes des boutons** | Les boutons que dessine le jeu. Auto suit la manette ou le clavier avec lequel vous jouez. | Auto, Xbox, PlayStation, Clavier | Auto | tout de suite |
| **Intensité des vibrations** | 100 % : la force que le jeu demande. | 25 %, 50 %, 75 %, 100 % | 100 % | tout de suite |

> [!NOTE]
> Sur une manette PlayStation, **Affichage + Menu** s'affiche Créer + Options.

## Préréglages clavier et souris

La page Commandes du lanceur propose deux préréglages clavier et souris ; aucun ne change la disposition de la manette physique.

| Préréglage | Sélection | Touches | Affectations de référence propres à Indica |
| --- | --- | --- | --- |
| **Indica Classic** | Par défaut pour les nouvelles installations et la sélection de contrôle du lanceur | Touches partagées inspirées de RDR2 : `A = Shift, Enter`, `Y = F`, `DpadRight = E, Right`, `LT = Mouse2`, `RT = Mouse1`, tangage avion sur Numpad8/Numpad5 et roulis sur Numpad4/Numpad6 ; `SprintMode = holda` (maintenir Shift/Enter pour sprinter) | `Dive = Z`, `Headlights = H`, `QuickThrow = T`, `SwitchShoulder = X`, `VehicleAim = Mouse2`, `Horn = G`, `Handbrake = Space`, `AircraftGear = G`, `Focus = CapsLock, Mouse4`, `RightStickMouse = Alt` |
| **Indica Modern** | Non sélectionné par défaut ; les touches actuelles existantes correspondent ici | La disposition précédente inchangée, avec `SprintMode = tap` | `Dive = Ctrl` et les mêmes autres touches actuelles |

Choisir un préréglage est volontaire : le lanceur n'écrit les réglages partagés de touches, caméra souris, style d'invites et mode de sprint qu'après votre choix. Il n'écrase jamais silencieusement un `overlay.toml`, un `bindings.ini` ou d'autres réglages existants. Aucun préréglage ne lie de touche de fonction ou de raccourci de panneau (F4, F5-F8, F9, F10, F12, Insert), et aucune correspondance de manette physique n'est écrite.

**Limite du sous-ensemble partagé :** le moteur n'applique que la disposition clavier/souris partagée (`keys*`, `mouse.vehicle_camera`, `prompts.style`, `on_foot.sprint_mode`). Les actions propres à Indica (`Dive`, `Headlights`, `QuickThrow`, `SwitchShoulder`, `VehicleAim`, `Horn`, `Handbrake`, `AircraftGear`, `Focus`, `RightStickMouse`) et les options numériques propres à Indica restent dans la disposition de référence et ne sont pas appliquées par le moteur ; choisir un préréglage ne prétend pas que ces affectations prennent effet. `Indica Classic` et `Indica Modern` ne diffèrent que par `on_foot.sprint_mode` dans les sections partagées.

## Touches du clavier

Chaque ligne prend deux touches. Validez, puis appuyez sur la nouvelle touche ; les boutons de la souris marchent aussi. ← → choisissent la première ou la seconde, Suppr la vide. Si une autre ligne utilise déjà la touche, appuyez encore pour la déplacer ici, ou sur Tab pour échanger les deux.

| Paramètre | Ce qu'il fait | Choix | Par défaut | S'applique |
| --- | --- | --- | --- | --- |
| **Touches pour** | La situation dont les touches sont listées. Chacune a les siennes, et le jeu en change tout seul. | À pied, Véhicule, Bateau, Aérien, Passager, Menus | À pied | tout de suite |
| **Bouton A** à **Stick droit : droite** | Une ligne par bouton et par direction de la manette : les touches qui les jouent. | deux touches | selon la disposition | tout de suite |
| **Sprint** | Maintenue en se déplaçant : sprinte à la façon de **Touche de sprint**. | deux touches | aucune | tout de suite |
| **Marcher** | Maintenue : les touches de déplacement font marcher lentement. | deux touches | aucune | tout de suite |
| **Visée stable** | Maintenue en visée zoomée : la souris tourne plus lentement. | deux touches | aucune | tout de suite |
| **Baisser la sensibilité**, **Augmenter la sensibilité** | Chaque appui change la sensibilité de la souris de 15 % et l'enregistre. | deux touches | aucune | tout de suite |
| **Libérer le curseur** | Un appui laisse le pointeur sortir de la fenêtre, un autre le reprend. | deux touches | aucune | tout de suite |
| **Vue à la première personne** | Un appui bascule entre la première et la troisième personne. | deux touches | aucune | tout de suite |
| **Touche de sprint** | Ce que presse **Sprint** quand vous vous déplacez. | Taper A, Maintenir A, Clic du stick gauche, Maintenir le stick gauche | Taper A | tout de suite |
| **Vitesse de marche** | La course du stick gauche tant que **Marcher** est maintenue. | 20 % à 80 % | 40 % | tout de suite |
| **Visée** | Clavier et souris seulement. Basculer : un appui commence la visée, le suivant l'arrête. | Maintenir, Basculer | Maintenir | tout de suite |
| **Lacet à gauche**, **Lacet à droite**, **Roulis à gauche**, **Roulis à droite**, **Tirer en vol** | Maintenues : tournent, inclinent et tirent en avion ou en hélicoptère, sans les boutons que le téléphone utilise aussi. | deux touches | Q et D pour le lacet, aucune pour les autres | tout de suite |
| **Rétablir toutes les touches** | Les touches par défaut suivent les positions : ZQSD en AZERTY. | | | tout de suite |

Les lignes de **Sprint** à **Visée** sont listées pour À pied, celles de **Lacet à gauche** à **Tirer en vol** pour Aérien.

## Souris

| Paramètre | Ce qu'il fait | Choix | Par défaut | S'applique |
| --- | --- | --- | --- | --- |
| **Souris** | Contrôle la caméra, et le pointeur dans les menus du jeu. Si vous l'activez en cours de partie, les boutons et la molette marchent tout de suite, le reste au prochain lancement. | Désactivé, Activé | Activé | tout de suite |
| **Sensibilité en lunette** | En visée, dans une lunette ou des jumelles. La rotation suit le zoom. | Comme la souris, 0,25× à 6× | Comme la souris | tout de suite |
| **Force de la visée stable** | La part de la sensibilité en lunette gardée tant que **Visée stable** est maintenue. | 10 % à 100 % | 30 % | tout de suite |
| **Sensibilité en véhicule** | 1× : comme à pied. | 0,25× à 3× | 1× | tout de suite |
| **Sensibilité verticale** | 1× : de haut en bas comme de gauche à droite. | 0,25× à 3× | 1× | tout de suite |
| **Inverser la molette** | Inverse le sens de la molette : arme précédente et arme suivante sont échangées. | Désactivé, Activé | Désactivé | tout de suite |
| **Zoomer à la molette** | Dans une lunette ou des jumelles, chaque cran zoome au lieu de changer d'arme. | Désactivé, Activé | Activé | tout de suite |
| **Vitesse de rotation de la caméra** | Lève la limite que le jeu met à la rotation de la caméra, pour toutes les commandes ou pour la souris seule. | Illimitée, Souris illimitée, Limite du jeu | Illimitée | prochain lancement |
| **Clavier et souris** | Peuvent être ignorés tant qu'une manette est branchée. F10 et les autres touches de Indica marchent toujours. | Actifs, Ignorés si une manette est branchée | Actifs | tout de suite |
| **Clavier-souris natif** | Expérimental, affiché là où il est proposé. Chaque touche envoie au jeu sa propre action, selon ce que vous faites. | Désactivé, Activé | Désactivé | tout de suite |

## Véhicules et direction

Ces deux lignes comptent pour tous les véhicules :

| Paramètre | Ce qu'il fait | Choix | Par défaut | S'applique |
| --- | --- | --- | --- | --- |
| **Touche de direction à la souris** | Maintenue : la souris dirige ou pilote. Si une ligne plus bas est sur Toujours, elle fait au contraire tourner la vue. | deux touches | aucune | tout de suite |
| **Touches de direction** | Progressive : les touches tournent le volant peu à peu, comme un stick. Immédiate : braquage complet d'un coup. | Immédiate, Progressive | Progressive | tout de suite |

### Véhicule

| Paramètre | Ce qu'il fait | Choix | Par défaut | S'applique |
| --- | --- | --- | --- | --- |
| **Direction à la souris** | Voitures et motos. Avec la touche : la souris dirige tant que **Touche de direction à la souris** est maintenue. Toujours : elle dirige tout le temps. | Avec la touche, Toujours | Avec la touche | tout de suite |
| **Vitesse de direction** | Jusqu'où tourne un mouvement de souris. La direction revient quand la souris s'arrête. | 10 % à 100 % | 50 % | tout de suite |
| **Pencher les motos** | Tirez la souris vers vous pour pencher en arrière, poussez-la pour pencher en avant. | Désactivé, Activé | Activé | tout de suite |
| **Caméra de la voiture**, **Caméra de la moto** | Les choix de **Caméra du véhicule**, pour une seule sorte de véhicule. | Auto, Libre, Comme sur console | celui de **Caméra du véhicule** | tout de suite |

### Bateau

| Paramètre | Ce qu'il fait | Choix | Par défaut | S'applique |
| --- | --- | --- | --- | --- |
| **Direction à la souris**, **Vitesse de direction** | Les deux mêmes, pour les bateaux. | comme plus haut | comme plus haut | tout de suite |
| **Caméra du bateau** | Les choix de **Caméra du véhicule**, pour les bateaux. | Auto, Libre, Comme sur console | celui de **Caméra du véhicule** | tout de suite |

### Aérien

| Paramètre | Ce qu'il fait | Choix | Par défaut | S'applique |
| --- | --- | --- | --- | --- |
| **Vol à la souris**, **Vitesse de direction** | Les deux mêmes, pour les avions et les hélicoptères. | comme plus haut | comme plus haut | tout de suite |
| **Souris à gauche et à droite** | Roulis incline l'appareil, Lacet tourne son nez. | Roulis, Lacet | Roulis | tout de suite |
| **Inverser le tangage** | Pousser la souris lève le nez. | Désactivé, Activé | Désactivé | tout de suite |
| **Caméra de l'avion**, **Caméra de l'hélicoptère** | Les choix de **Caméra du véhicule**, pour une seule sorte d'aéronef. | Auto, Libre, Comme sur console | celui de **Caméra du véhicule** | tout de suite |

## Sticks

En jeu seulement : les menus et la roue des armes gardent la poussée complète.

| Paramètre | Ce qu'il fait | Choix | Par défaut | S'applique |
| --- | --- | --- | --- | --- |
| **Sensibilité du stick gauche** | Sous 100 %, une poussée complète déplace moins. | 25 % à 200 % | 100 % | tout de suite |
| **Courbe du stick gauche** | Quadratique : plus précis sur les petits mouvements, même vitesse à fond. | Linéaire, Quadratique | Linéaire | tout de suite |
| **Sensibilité du stick droit** | Sous 100 %, une poussée complète tourne la caméra moins vite. | 25 % à 200 % | 100 % | tout de suite |
| **Courbe du stick droit** | Comme pour le stick gauche. | Linéaire, Quadratique | Linéaire | tout de suite |

## DualSense et voyants

| Paramètre | Ce qu'il fait | Choix | Par défaut | S'applique |
| --- | --- | --- | --- | --- |
| **Gâchettes adaptatives** | L2 et R2 résistent et vibrent quand vous tirez et conduisez. DualSense seulement. | Désactivé, Activé | Activé | tout de suite |
| **Force des gâchettes** | 100 % : la force que le jeu demande. | 25 %, 50 %, 75 %, 100 % | 100 % | tout de suite |
| **Retour haptique** | Par câble USB, la vibration passe par les actionneurs de la manette ; sans fil, par sa vibration améliorée. Désactivé : la vibration classique. | Désactivé, Activé | Activé | tout de suite |
| **Retour haptique PS5 (expérimental)** | Les vibrations PS5 du jeu sur les actionneurs de la DualSense, en USB ou en Bluetooth. Auto : pour une manette connectée avant le lancement. | Désactivé, Auto, Activé | Désactivé | prochain lancement |
| **Pavé tactile** | Un balayage appuie sur la croix directionnelle. Avec le clic partagé, la moitié droite est Menu et la gauche Affichage. | Bouton seulement, Balayages, Balayages et clic partagé | Balayages | tout de suite |
| **Barre lumineuse** | Les couleurs du jeu, sur une DualSense ou une DualShock 4. Désactivé : la manette garde la sienne. | Désactivé, Activé | Activé | tout de suite |
| **Lumière du bouton Xbox** | Suit les couleurs du jeu. Désactivé la laisse telle quelle. | Désactivé, Activé | Activé | prochain lancement |
| **Lueur des vibrations** | La lumière de la manette s'intensifie avec les fortes vibrations. | Désactivé, Activé | Activé | prochain lancement |
| **Voyant du joueur** | Garde allumé le voyant du joueur 1 de la DualSense. | Désactivé, Activé | Activé | prochain lancement |

## Boutons de la manette

Une ligne par bouton : validez, puis appuyez sur le bouton à utiliser à sa place. Un bouton déjà pris est échangé avec lui. Les noms suivent la dernière manette utilisée, et les sticks ne se réassignent pas.

**Lacet sur LB et RB**, au-dessus d'eux, sert en avion et en hélicoptère : LB et RB tournent l'appareil, X maintenu ouvre la roue des armes et A tire. Désactivé par défaut, il s'applique tout de suite.

**Rétablir tous les boutons de la manette** remet chaque bouton à sa place.

Quand un des trois volets de la manette est choisi (**Sticks**, **DualSense et voyants**, **Boutons de la manette**), le texte de droite donne la manette branchée, sa liaison et sa batterie, ou « Aucune manette branchée ».
