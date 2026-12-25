# Paramètres rapides

`Docs / Menu en jeu (F10) / Paramètres rapides`

Un préréglage pour tous les graphismes, puis les paramètres que les joueurs changent le plus.

**Sur cette page :** [Préréglage](#préréglage) · [Après un choix](#après-un-choix) · [Les lignes](#les-lignes)

## Préréglage

**Préréglage** règle toute l'image en un choix. Validez pour ouvrir la liste ; ← → passent d'un préréglage fourni à l'autre.

| Préréglage | Ce que vous obtenez |
| --- | --- |
| **Console** | Même image que sur la console : ni mise à l'échelle ni génération d'images, textures complètes et FPS du jeu. Lourd pour la plupart des PC. |
| **Équilibré**, pour ce PC | Une image nette qui reste fluide sur cette carte graphique : la meilleure mise à l'échelle qu'elle accepte, le ray tracing si elle en est capable, des textures adaptées à sa VRAM. Il suit les [paramètres conseillés](recommendations.fr.md) du lanceur. Sur une carte de 6 Go, c'est **Performance** qui est marqué pour ce PC. |
| **Qualité** | Pour une carte qui a de la réserve : mise à l'échelle en Qualité, ou taille native jusqu'en 1080p, ombres et ray tracing en Élevée, pas d'images générées, textures complètes à partir de 10 Go de mémoire vidéo. Ce que vous aviez réglé plus haut ne bouge pas. |
| **Performance** | Plus de FPS : mise à l'échelle en Performance, ombres et ray tracing allégés, distance d'affichage à 80 %, foule et trafic à 70 %. Une carte qui génère des images et a plus de 8 Go reçoit aussi la génération d'images ×2, avec **Génération automatique**. |
| **FPS d'abord** | Plus de FPS sans images générées, avec une image moins nette : pas de ray tracing, mise à l'échelle en Performance, ombres et reflets légers, distance d'affichage à 70 %, foule et trafic à 50 %. Une carte de moins de 7 Go garde le ray tracing : sans lui, les cibles de rendu n'y partagent plus leur VRAM. |
| **PS5 Pro** | Proche de l'image d'une PS5 Pro : 2560 × 1440 en taille native, avec le ray tracing. Le jeu tourne à 30 FPS et la génération d'images les double. Proposé quand la console est la Series X. |
| **RTX 5090 Ultra HQ, DLAA** et **RTX 5090 Ultra HQ, DLSS** | Chaque paramètre au plus haut pour un écran 4K HDR, en taille native ou avec DLSS Qualité, et la génération d'images ×2. Ils activent aussi le HDR, DLSS 5 et Frame Warp ; les deux derniers sont expérimentaux. Proposés seulement avec une RTX 5090 de bureau. |
| Les vôtres | Les préréglages que vous avez enregistrés, ici ou dans le lanceur. |

- Votre limite de FPS ne change pas. Seuls **Console**, qui remet celle du jeu, et **PS5 Pro** y touchent.
- **Console**, **Équilibré**, **Qualité**, **Performance** et **FPS d'abord** ne changent que des lignes de [Graphismes](f10-graphics.fr.md). Les autres changent aussi [Affichage](f10-display.fr.md), et ceux de la RTX 5090 changent [Système](f10-system.fr.md) en plus.
- Le ray tracing change au prochain lancement : la barre en bas du menu prévient quand un préréglage l'attend.

## Après un choix

- **Annuler** (Suppr, ou X à la manette) remet ce que vous aviez. Le bouton reste à côté du nom jusqu'à votre prochain changement.
- Si vous changez une des lignes que règle un préréglage, son nom devient **Personnalisé**, avec le compte : « Depuis Qualité, 2 paramètres modifiés ».
- **Rétablir** (Suppr, ou X) revient au préréglage.
- **Enregistrer** (S, ou Y) garde vos paramètres dans un préréglage à vous, nommé d'après son contenu, comme « DLSS Qualité, 1440p ». Le lanceur le montre aussi, et c'est là qu'on le renomme ou le supprime.

## Les lignes

Ce sont des lignes des autres pages, montrées une deuxième fois : un changement fait d'un côté apparaît de l'autre.

| Ligne | En bref | Décrite dans |
| --- | --- | --- |
| **Mode d'affichage** | Une fenêtre ou tout l'écran | [Affichage](f10-display.fr.md) |
| **Résolution** | La résolution envoyée à l'écran | [Affichage](f10-display.fr.md) |
| **Limite de FPS** | Les FPS affichés à ne pas dépasser | [Graphismes](f10-graphics.fr.md#fps-et-latence) |
| **La limite porte sur** | Les FPS affichés ou les FPS rendus | [Graphismes](f10-graphics.fr.md#fps-et-latence) |
| **Mise à l'échelle** | Rendu à une résolution plus basse, puis mise à l'échelle : le plus gros gain de FPS | [Graphismes](f10-graphics.fr.md#mise-à-l-échelle) |
| **Mode de mise à l'échelle** | Plus bas : plus de FPS, image moins nette | [Graphismes](f10-graphics.fr.md#mise-à-l-échelle) |
| **Génération d'images** | Ajoute des images entre celles rendues par le jeu | [Graphismes](f10-graphics.fr.md#fps-et-latence) |
| **Ray tracing** | Ombres, reflets et éclairage indirect en ray tracing | [Graphismes](f10-graphics.fr.md#éclairage) |
| **Détail des textures** | Un ou deux niveaux en moins quand la mémoire vidéo manque | [Graphismes](f10-graphics.fr.md#détails) |
| **HDR** | Pour un écran dont le HDR est activé dans Windows | [Affichage](f10-display.fr.md#luminosité-et-couleurs) |
