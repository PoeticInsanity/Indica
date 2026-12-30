# Overlay

`Docs / Menu en jeu (F10) / Overlay`

Ce qui s'affiche par-dessus le jeu pendant que vous jouez : le panneau de performances (F9), les alertes et le témoin de préparation des shaders.

**Sur cette page :** [Le panneau et ses touches](#le-panneau-et-ses-touches) · [Ce que dit le panneau](#ce-que-dit-le-panneau) · [Apparence](#apparence) · [Sections du panneau avancé](#sections-du-panneau-avancé) · [Benchmark et mesures](#benchmark-et-mesures)

## Le panneau et ses touches

| Paramètre | Ce qu'il fait | Choix | Par défaut | S'applique |
| --- | --- | --- | --- | --- |
| **Panneau de performances** | L'affiche sur le jeu. | Désactivé, Activé | Désactivé | tout de suite |
| **Vue à l'ouverture** | La vue montrée en premier. | Simple, Avancée | Simple | tout de suite |
| **FPS seuls en vue simple** | Ne laisse que les FPS dans la vue simple : ni courbe, ni temps du CPU et du GPU, ni mémoire, ni conseils. Quand la génération d'images est active, l'autre chiffre reste en dessous, en plus petit. | Désactivé, Activé | Désactivé | tout de suite |
| **Position du panneau** | Le coin de l'écran. | Haut gauche, Haut droite, Bas gauche, Bas droite | Haut gauche | tout de suite |
| **FPS en grand** | FPS écrits en grand dans le panneau. Les autres s'affichent en plus petit quand la génération d'images est active. | Affichés, Rendus | Affichés | tout de suite |
| **Indica Flow dans F9** | Les images de [Indica Flow](f10-graphics.fr.md) comptent toujours dans les FPS et les 1 % low. Activé, le panneau dit combien viennent de lui, ou pourquoi il est en pause ; l'onglet Performances du lanceur aussi. | Désactivé, Activé | Désactivé | tout de suite |
| **Touche du panneau** | Affiche une vue, puis l'autre, puis masque le panneau. | une touche | F9 | tout de suite |
| **Touche du panneau avancé** | Va droit à la vue avancée. Les touches du jeu sont refusées. | une touche | Inser | tout de suite |
| **Alertes de performance** | Auto : un court message quand la VRAM ou la mémoire du PC manque, ou quand le disque du jeu ne répond plus, avec ce qu'il faut faire. Toujours : ce qui limite les FPS reste aussi en bas à droite. F11 les masque. | Désactivé, Auto, Toujours | Auto | tout de suite |
| **Indicateur de préparation des shaders** | En bas à droite, seulement pendant la préparation des shaders en jeu. | Désactivé, Activé | Activé | tout de suite |

Tant que le menu est ouvert, le panneau garde sa place s'il tient à côté. Si sa vue est trop large, la vue simple la remplace jusqu'à ce que vous fermiez le menu, sauf si l'écran est trop petit ; cette page montre votre vue en petit. Maintenez C, ou LT à la manette, pour le voir à sa place et à sa taille pendant que vous les changez ; panneau en bas, la ligne que vous changez passe en haut.

## Ce que dit le panneau

| Sur le panneau | Sens |
| --- | --- |
| Le grand chiffre | Les FPS que montre l'écran, ou ceux du jeu sans les images générées quand **FPS en grand** est sur Rendus. |
| **rendus** | Avec la génération d'images : les images rendues par seconde, celles du jeu et celles de Indica Flow. |
| **33 + 33 Indica Flow** | Avec **Indica Flow dans F9**, quand il tourne : les images du jeu lui-même, puis celles qu'il ajoute. Les deux font le grand chiffre. Avec la génération d'images, sa part est à côté des images rendues. |
| **limite** | La limite de FPS est atteinte. |
| **limite VRR** | La limite de FPS pour le VRR est atteinte. |
| La courbe | Le temps entre deux images du jeu, la dernière à droite. Un pic est une saccade. La ligne pointillée marque 30 FPS. |
| **1 % low** | Les FPS des images les plus lentes, une sur cent, sur les dix dernières secondes. Plus ils sont proches du grand chiffre, plus le jeu est fluide. |
| **CPU**, **GPU** | Le temps que le processeur et la carte graphique passent sur une image. Celui qui limite les FPS est en orange. Aucun ne l'est quand autre chose les limite (la limite de FPS, la mémoire), ni quand on ne peut pas dire lequel. |
| **VRAM** | La mémoire vidéo occupée. En jaune quand elle est presque pleine, en rouge quand elle l'est. |
| **latence** | Le temps entre le moment où le jeu lit la manette, le clavier ou la souris et celui où l'image qui en tient compte part vers l'écran, en moyenne sur une seconde. Le délai de la manette, celui de l'écran et le temps où l'image l'attend n'y sont pas ; cette attente est plus longue quand **Autoriser le tearing** est désactivé. **latence estimée** veut dire que la dernière partie est calculée, car la génération d'images du fabricant de la carte montre les images elle-même. |
| La ligne du bas | Ce qui demande votre attention : mémoire presque pleine et quoi changer, shaders en cours de compilation, génération d'images suspendue et pourquoi. |

La vue avancée ajoute :

| Sur le panneau | Sens |
| --- | --- |
| **0,1 % low**, **plus longue**, **saccades** | L'image la plus lente sur mille, l'image la plus longue, et celles qui ont pris plus du double du temps habituel, sur les dix dernières secondes. |
| Le trait fin sur les barres CPU et GPU | Le temps dont dispose une image : celui de la limite de FPS, sinon celui de la fréquence de l'écran, sinon celui de 30 ou 60 FPS. |
| Le détail de la VRAM et de la RAM | Les trois plus gros usages de la mémoire vidéo, et ce que Indica prend de la mémoire du PC. |
| Les étapes du rendu | Chaque étape, de la résolution de rendu jusqu'à l'écran, avec le temps que DLSS 5 et la génération d'images prennent au GPU. Avec **Indica Flow dans F9**, il est juste après le rendu du jeu, avec les images qu'il ajoute chaque seconde, **+33 FPS** ; estompé, il est activé mais en pause. Quand la rangée est trop étroite pour toutes les étapes, celle en pause n'y est pas. |
| La ligne **Indica Flow** | Avec **Indica Flow dans F9** : pourquoi il n'ajoute pas d'images en ce moment, avec les mots de sa ligne dans F10. Vide tant qu'il tourne : l'étape dit ce qu'il ajoute. Quand les étapes du rendu sont masquées, la ligne le dit à leur place. Ni l'une ni l'autre n'est là quand Indica Flow est désactivé. |
| La dernière ligne | La version de Indica, la console, le mode à faible latence, le processeur, la carte graphique et le temps de jeu. La version du pilote est dans l'export du diagnostic du lanceur. |

Un chiffre que Indica ne connaît pas n'est pas affiché.

## Apparence

| Paramètre | Ce qu'il fait | Choix | Par défaut | S'applique |
| --- | --- | --- | --- | --- |
| **Opacité du fond** | À 0 %, la vue simple n'a plus de fond. La vue avancée garde au moins 40 %. | 0 % à 100 %, par 5 | 88 % | tout de suite |
| **Taille des panneaux** | Pour ce panneau et celui du benchmark. Réduite si l'écran est trop petit. | 0,5× à 2× | 1× | tout de suite |
| **Fond de la vue simple** | Désactivé le masque et garde votre opacité pour plus tard. | Désactivé, Activé | Activé | tout de suite |
| **Bandeau en haut au centre** | Fait de la vue simple un bandeau en haut. Il revient au coin choisi si la largeur manque. | Désactivé, Activé | Désactivé | tout de suite |
| **Fermer directement la vue simple** | La touche du panneau masque la vue simple sans passer par la vue avancée. | Désactivé, Activé | Désactivé | tout de suite |
| **Préparation des shaders au lancement** | Comment s'affiche la préparation des shaders au début de la partie. La pastille laisse le jeu visible ; le jeu tourne dans les deux modes. | Pastille discrète, Plein écran | Pastille discrète | tout de suite |

## Sections du panneau avancé

Un interrupteur pour chaque partie de la vue avancée, toutes activées par défaut et appliquées tout de suite : **Régularité des images**, **Courbe des temps par image**, **Processeur**, **Carte graphique**, **Mémoire**, **Étapes du rendu** et **PC et versions**. La vue simple ne change pas.

## Benchmark et mesures

| Paramètre | Ce qu'il fait | Choix | Par défaut | S'applique |
| --- | --- | --- | --- | --- |
| **Taille du panneau de benchmark** | Pendant un benchmark, son panneau remplace celui-ci. Compact affiche seulement le temps restant pendant la mesure ; Complet, la vue avancée. La touche du panneau passe de l'un à l'autre, puis masque le panneau. | Compact, Complet | Compact | tout de suite |
| **Position du panneau de benchmark** | Où il s'affiche. | les quatre coins, Haut centre, Bas centre | Haut gauche | tout de suite |
| **Mesurer cette partie** | Écrit les temps par image, les shaders compilés et la mémoire, minute par minute, dans `%APPDATA%\Indica\sessions`. Rien ne quitte votre PC. Affiché dans une partie lancée par le lanceur. | Désactivé, Activé | Désactivé | tout de suite |
| **Limité par** | Pour information : ce qui a limité les FPS sur les 2 dernières secondes (GPU, processeur, VRAM, mémoire vive (RAM), limite de FPS, limite de FPS pour le VRR ou préparation des shaders). | | | |
