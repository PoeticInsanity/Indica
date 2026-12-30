# Affichage

`Docs / Menu en jeu (F10) / Affichage`

Ce qui arrive à votre écran : la fenêtre, la résolution, la luminosité et le HDR, la caméra et les effets d'écran.

**Sur cette page :** [Écran](#écran) · [Luminosité et couleurs](#luminosité-et-couleurs) · [Calibrage HDR du jeu](#calibrage-hdr-du-jeu) · [Caméra](#caméra) · [Effets d'écran](#effets-d-écran)

## Écran

| Paramètre | Ce qu'il fait | Choix | Par défaut | S'applique |
| --- | --- | --- | --- | --- |
| **Mode d'affichage** | Alt+Entrée et F11 changent aussi de mode. | Fenêtré, Plein écran | Plein écran | tout de suite |
| **Résolution** | La résolution envoyée à l'écran. Les choix suivent le **Format d'image** et ajoutent celles de votre écran. Une résolution avec laquelle le jeu ne démarrerait pas sur cette console est grisée. | en 16:9 : 3840 × 2160, 2560 × 1440, 1920 × 1080, 1664 × 936, 1280 × 720 | celle de l'écran, 1440p au plus ; 1920 × 1080 en Series S et en 16:9 | prochain lancement |
| **Format d'image** | Un format plus large montre davantage sur les côtés. Écran prend celui de votre moniteur. | 16:9, Écran (auto), 16:10, 21:9, 32:9 | Écran (auto) ; 16:9 en fenêtre | prochain lancement |
| **Ajustement de l'image** | Quand le jeu et l'écran n'ont pas le même format d'image. Étiré déforme l'image. | Bandes noires, Étiré | Bandes noires | tout de suite |
| **Interface ultra-large** | Position du HUD et des menus. Affichée quand l'image est plus large que le 16:9. | Bords de l'écran, Centrée 16:9 | Bords de l'écran | prochain lancement |
| **Autoriser le tearing** | Activé permet le rafraîchissement variable (VRR). Désactivé synchronise les images avec l'écran, images générées comprises. | Désactivé, Activé | Activé | prochain lancement |

En mode fenêtré, chaque jeu rouvre sa fenêtre là où vous l'avez laissée, à la même taille. La fenêtre est de nouveau centrée si la taille ou l'échelle de l'écran, ou la **Résolution**, a changé.

Pour un rendu à une résolution plus basse sans changer ce que reçoit l'écran, passez par **Mise à l'échelle**, dans [Graphismes](f10-graphics.fr.md#mise-à-l-échelle).

## Luminosité et couleurs

| Paramètre | Ce qu'il fait | Choix | Par défaut | S'applique |
| --- | --- | --- | --- | --- |
| **Luminosité (SDR)** | Le gamma du jeu : 15 est celui de la console (2,4). C'est aussi la luminosité de la page Paramètres du jeu : le dernier changement est gardé. | 0 à 30 | 15 | tout de suite |
| **Filtre de couleur** | Réduit la teinte jaune de l'image, en SDR et en HDR. Plus la valeur est élevée, plus l'effet est marqué. L'interface garde ses couleurs. Si le filtre ne peut pas être appliqué, cette ligne et le lanceur disent pourquoi. | Désactivé, 25 %, 50 %, 75 %, 100 % | Désactivé | tout de suite |
| **HDR** | Auto suit le HDR de Windows sur l'écran du jeu. Le jeu montre alors ses propres paramètres HDR. | Désactivé, Activé, Auto | Désactivé | prochain lancement |

Les lignes suivantes apparaissent quand **HDR** n'est pas désactivé :

| Paramètre | Ce qu'il fait | Choix | Par défaut | S'applique |
| --- | --- | --- | --- | --- |
| **Rendu HDR** | Adouci : à partir de 200 nits, les lumières vives éblouissent moins. Contrasté : des ombres plus profondes et des clairs plus vifs. L'interface garde sa luminosité. | D'origine, Adouci, Contrasté | D'origine | tout de suite |
| **Pic de luminosité** | Pic de luminosité annoncé au jeu. Il se règle ensuite dans le menu HDR du jeu. Écran : le pic que donne Windows. | Écran, 400, 600, 800, 1000, 1500, 2000, 4000 nits | Écran | prochain lancement |
| **Luminosité de l'interface** | La luminosité du HUD et des menus. | 80 à 500 nits | 200 nits, comme sur la console | tout de suite |
| **Niveau de noir** | Niveau de noir annoncé au jeu. Écran : celui que donne Windows. | Écran, 0,0001 à 0,1 nit | Écran | prochain lancement |
| **Dolby Vision** | Demande l'option « Utiliser le mode Dolby Vision » de Windows. Auto retire les métadonnées HDR10 du jeu tant que Windows envoie du Dolby Vision. | Désactivé, Activé, Auto | Auto | prochain lancement |
| **Maintien Dolby Vision** | Expérimental. Garde Windows aux commandes de l'affichage pendant une partie en Dolby Vision, grâce à une fenêtre d'un pixel. Peut ajouter un peu de latence. | Désactivé, Activé | Désactivé | prochain lancement |

## Calibrage HDR du jeu

Un volet avec les paramètres HDR du jeu lui-même, affiché quand **HDR** n'est pas désactivé. Ce sont aussi les curseurs de la page
Paramètres du jeu : le dernier changement est gardé.

| Paramètre | Ce qu'il fait | Choix | Par défaut | S'applique |
| --- | --- | --- | --- | --- |
| **Hautes lumières** | Les lumières les plus vives. Réglez-les sur le pic de votre écran. | 400 à 4000 nits | 1000 nits | tout de suite |
| **Profondeur des noirs** | Plus bas : des noirs plus profonds. À monter si les ombres perdent du détail. | 0 à 100 | 50 | tout de suite |
| **Luminosité** | La luminosité générale ; les hautes lumières restent sous le pic. | 0 à 100 | 50 | tout de suite |

## Caméra

| Paramètre | Ce qu'il fait | Choix | Par défaut | S'applique |
| --- | --- | --- | --- | --- |
| **Vue à la première personne** | Par les yeux du personnage, à pied et en conduisant. Une touche peut la basculer : voir [Touches du clavier](f10-controls.fr.md#touches-du-clavier). | Désactivé, Activé | Désactivé | tout de suite |
| **Champ de vision à la première personne** | Affiché à la première personne. Le zoom fonctionne toujours. | Par défaut, 70° à 120° | Par défaut | tout de suite |
| **Champ de vision à pied** | Troisième personne. La visée garde son zoom. | Par défaut, 85° à 120° | Par défaut | tout de suite |
| **Champ de vision en véhicule** | Troisième personne. | Par défaut, 85° à 120° | Par défaut | tout de suite |

Les angles sont horizontaux, en 16:9. Par défaut garde celui du jeu.

## Effets d'écran

Dans le lanceur, **Style de l'image** règle ensemble la première et la quatrième ligne ci-dessous : **Style PC** désactive **Flou de mouvement** et **Vignettage**, **Comme sur console** rend les deux au jeu. Il indique **Mixte** quand un seul est désactivé. Le premier démarrage du lanceur pose la même question.

| Paramètre | Ce qu'il fait | Choix | Par défaut | S'applique |
| --- | --- | --- | --- | --- |
| **Flou de mouvement** | Floute l'image dans les mouvements rapides. | Désactivé, Activé | celui du jeu | courte pause |
| **Longueur du flou** | La plus longue traînée. Affichée quand **Flou de mouvement** est activé. | 4, 8, 12, 16, 24, 32 | 16, comme sur console | tout de suite |
| **Force du flou** | Son intensité. Affichée quand **Flou de mouvement** est activé. | 0,25 ; 0,5 ; 0,75 ; 1 ; 1,5 ; 2 | 1, comme sur console | tout de suite |
| **Vignettage** | Désactivé : les coins de l'image ne sont plus assombris. | Désactivé, Activé | Activé | tout de suite |
| **Profondeur de champ** | Désactivé : tout reste net, cinématiques comprises. | Désactivé, Activé | Activé | tout de suite |
| **Brume de chaleur** | Désactivé : l'air ne tremble plus au-dessus des surfaces chaudes. | Désactivé, Activé | Activé | tout de suite |
| **Bords d'écran assombris** | Désactivé : plus de dégradés horizontaux ni verticaux sur les bords. | Désactivé, Activé | Activé | tout de suite |
| **Vignettage à la visée** | Désactivé : viser n'assombrit plus les coins et ne décale plus l'exposition. | Désactivé, Activé | Activé | tout de suite |
| **Vignettage de vitesse** | Désactivé : la vitesse n'assombrit plus les coins et ne décale plus l'exposition. | Désactivé, Activé | Activé | tout de suite |
| **Grain de film** | Le bruit fin que le jeu ajoute à l'image. Désactivé l'enlève. | Désactivé, Activé | Activé | tout de suite |
| **Reflets d'objectif** | Désactivé : le soleil et les lumières vives ne laissent plus de reflets sur l'objectif. | Désactivé, Activé | Activé | tout de suite |
| **Bandes noires des cinématiques** | Désactivé : plus de bandes en haut et en bas des cinématiques et de la caméra d'inactivité. | Désactivé, Activé | Activé | prochain lancement |
