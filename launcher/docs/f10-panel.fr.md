# Panneau de performances

`Docs / Menu en jeu (F10) / Panneau de performances`

Ce que le panneau de performances montre par-dessus le jeu, et ses touches. F9 l'ouvre, montre son autre vue, puis le masque.

## Ce qu'il dit

| Sur le panneau | Sens |
| --- | --- |
| Le grand chiffre | Les images par seconde que montre l'écran. |
| **rendues** | Avec la génération d'images : les images que le jeu rend lui-même chaque seconde. |
| **limite** | Une limite d'images retient le jeu. |
| La courbe | Le temps entre deux images du jeu, la dernière à droite. Un pic est un à-coup. La ligne pointillée marque 30 FPS. |
| **1 % bas** | La cadence des images les plus lentes, une sur cent, sur les mille dernières images (dix secondes au moins). Plus elle est proche du grand chiffre, plus le jeu est fluide. |
| **CPU**, **GPU** | Le temps que le processeur et la carte graphique passent sur une image du jeu. Celui qui freine est en orange. Aucun ne l'est quand une limite retient le jeu. |
| **VRAM** | La mémoire vidéo occupée. Jaune quand elle est presque pleine, rouge quand elle est pleine. |
| La ligne du bas | Ce qui demande votre attention : mémoire presque pleine et quoi changer, shaders en préparation, génération d'images suspendue et pourquoi. |

La vue avancée ajoute :

| Sur le panneau | Sens |
| --- | --- |
| **0,1 % bas**, **la plus longue**, **à-coups** | L'image la plus lente sur mille, l'image la plus longue, et celles qui ont pris plus du double du temps habituel, sur les mêmes images. |
| Le trait fin sur les barres CPU et GPU | Le temps dont dispose une image : celui de la limite d'images, sinon celui de la fréquence de l'écran, sinon celui de 30 ou 60 FPS. |
| Le détail de la VRAM et de la RAM | Les trois plus gros usages de la mémoire vidéo, et ce que Coroq prend de la mémoire du PC. |
| Le parcours de l'image | Chaque étape, de la taille rendue par le jeu jusqu'à l'écran, avec le temps que DLSS 5 et la génération d'images prennent à la carte. |
| La dernière ligne | Versions, console, processeur, carte graphique et pilote : ce que demande l'assistance. Une capture de cette vue suffit. |

Un chiffre que Coroq ne connaît pas n'est pas affiché.

## Réglages

| Réglage | Choix | Par défaut | S'applique | |
| --- | --- | --- | --- | --- |
| **Panneau de performances** | Désactivé, Activé | Désactivé | tout de suite | Affiche le panneau des performances sur le jeu. |
| **Vue à l'ouverture** | Simple, Avancée | Simple | tout de suite | La touche du panneau passe ensuite à l'autre vue. |
| **Grand chiffre** | Affichées, Rendues | Affichées | tout de suite | La cadence écrite en grand. L'autre s'affiche en plus petit quand la génération d'images est active. |
| **Position du panneau** | Haut gauche, Haut droite, Bas gauche, Bas droite | Haut gauche | tout de suite | |
| **Opacité du fond** | 40 % à 100 %, par 5 | 88 % | tout de suite | |
| **Touche du panneau** | une touche | F9 | tout de suite | Affiche une vue, puis l'autre, puis masque. |
| **Touche du panneau avancé** | une touche | Inser | tout de suite | Les touches du jeu sont refusées. |
| **Indicateur de compilation des shaders** | Désactivé, Activé | Activé | tout de suite | Coin inférieur, seulement pendant une compilation en jeu. |
| **Mesurer cette partie** | Désactivé, Activé | Désactivé | tout de suite | Temps d'image, shaders compilés et mémoire, minute par minute, dans le dossier de la partie sur ce PC (`%APPDATA%\Coroq\sessions`). Seulement dans une partie lancée par le lanceur. |
| **Régularité**, **Courbe des images**, **Processeur**, **Carte graphique**, **Mémoire**, **Parcours de l'image**, **PC et versions** | Désactivé, Activé | Activé | tout de suite | Les sections du panneau avancé. |
