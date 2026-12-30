# Benchmark et résultats

`Docs / Benchmark et résultats`

Tout ce que le lanceur mesure est dans l'onglet **Performances** de la page d'un jeu : les chiffres du jeu en cours, le benchmark et ses mesures, deux mesures côte à côte, et les parties passées.

**Sur cette page :** [Performance en un coup d’œil](#performance-en-un-coup-dœil) · [En direct](#en-direct) · [Le benchmark](#le-benchmark) · [Lancer une mesure](#lancer-une-mesure) · [Pendant la mesure](#pendant-la-mesure) · [Mesures](#mesures) · [Une mesure](#une-mesure) · [Régularité des images](#régularité-des-images) · [Comparer deux mesures](#comparer-deux-mesures) · [Comparer des paramètres](#comparer-des-paramètres) · [Captures d'écran](#captures-d-écran) · [Parties](#parties) · [Vos résultats restent sur ce PC](#vos-résultats-restent-sur-ce-pc) · [Quand une mesure s'arrête](#quand-une-mesure-s-arrête)

## Performance en un coup d’œil

En haut de l’onglet **Performances**, **Performance en un coup d’œil** résume les choix actuels avant toute mesure :

- **Génération d’images** — activée ou désactivée, avec son générateur et son multiplicateur.
- **Voie active** — comment les images générées atteignent l’affichage (par exemple NGX direct, FSR, XeSS ou désactivée) ; une voie non officielle est nommée comme telle.
- **Mémoire vidéo** — le budget et le total de la carte que le panneau peut établir, avec l’estimation pour les réglages actuels.
- **Dernière observation** — la plus forte utilisation de mémoire vidéo vue lors de la dernière session, lorsqu’elle a été enregistrée ; sinon le panneau dit qu’aucune observation n’existe encore.

L’indication en dessous précise que le panneau vient des réglages actuels et des capacités de la dernière session, et qu’il change avec la carte ou les réglages. Si la carte est inconnue ou qu’un chiffre manque, le panneau le dit au lieu d’afficher une valeur. Le panneau reste en haut de chaque vue de Performances.

## En direct

**En direct** passe en premier quand le jeu tourne, et n'existe qu'à ce moment-là. Il montre dans la fenêtre du lanceur les chiffres du panneau en jeu, pour un second écran : les FPS, la latence, le graphique des temps par image sur la dernière minute ou les dix dernières, et ce que font le processeur, la carte graphique et leur mémoire. Ce qui limite les FPS est en orange. Les 1 % et 0,1 % low portent sur les mille dernières images, dix secondes au moins.

Le panneau en jeu n'a pas besoin d'être affiché. Le jeu n'envoie ces chiffres que lorsque cette vue est à l'écran : rien n'est calculé quand l'onglet est caché ou la fenêtre réduite. Pendant un benchmark, la carte de la mesure la remplace. Un jeu lancé avant une mise à jour de Indica peut ne pas envoyer ses chiffres : la vue le dit alors, et F9 les affiche dans le jeu.

## Le benchmark

Créé par enzo_frnt et son équipe (licence GPL-3.0), adapté pour Indica. Une caméra scriptée survole six zones, à midi puis à 22 h, les mêmes sur chaque PC : Route des îles, Centre-ville, Côte, Route du port, Maison et Trajet rapide. Chaque mesure démarre une nouvelle partie, directement dans le monde ouvert : aucune sauvegarde n'est utilisée, et les vôtres ne sont jamais lues. À la fin, le jeu se ferme seul et la mesure s'ouvre dans l'onglet.

Préparez d'abord les shaders du jeu. Une mesure lancée avant qu'ils soient prêts compte les saccades des shaders compilés pendant la mesure : le lanceur le dit, propose de les préparer puis de lancer la mesure tout seul, et marque une mesure lancée quand même. Une mesure marquée n'est jamais comparée à celles dont les shaders étaient prêts.

## Lancer une mesure

**Lancer le benchmark**, dans l'onglet **Performances**, ouvre les choix.

| Paramètre | Choix | Effet |
| --- | --- | --- |
| **Paramètres** | **Les vôtres**, **Test GPU**, **Test CPU** | les paramètres du jeu pendant la mesure, plus bas |
| **Mesures** | 1, 2, 3, 4, 5, 10 | le parcours refait autant de fois dans la même partie ; la série donne la moyenne et l'écart |
| **Tour de chauffe** | désactivé par défaut | un tour avant ceux qui sont mesurés : des résultats plus stables. Sans lui, deux mesures peuvent s'écarter de 3 % |
| **Sans panneau** | activé ou non | rien ne s'affiche par-dessus le jeu pendant la mesure ; la progression reste dans le lanceur |
| **Note** | texte libre, 500 caractères | un overclocking, un undervolting, ce qui tournait à côté du jeu |

La durée vient des mesures précédentes de ce PC dès qu'il en a. Une ligne avertit quand d'autres programmes occupent plus de 15 % du processeur : fermez-les d'abord.

| Paramètres | Ce que la mesure utilise |
| --- | --- |
| **Les vôtres** | les paramètres du jeu tels que vous les avez faits |
| **Test GPU** | 4K native, calculée et affichée en 3840 × 2160, ray tracing là où la carte le permet, ni mise à l'échelle ni limite de FPS |
| **Test CPU** | 1280 × 720, mise à l'échelle en Performance (DLSS sur une carte RTX, FSR sinon), ray tracing désactivé, sans limite de FPS |

**Test GPU** et **Test CPU** tournent en Series X, sans génération d'images, images rendues en plus ni Ray Reconstruction, Reflex coupé, avec des paramètres à eux : les vôtres reviennent à la partie suivante. Ce qui n'est pas nommé ici est aux valeurs par défaut de Indica, quoi que vous ayez choisi ; seuls la langue, le son et l'écran restent les vôtres. Trois choses dépendent encore de la carte : le ray tracing, la mise à l'échelle du test CPU et la mémoire de streaming, que le launcher choisit pour la carte. Si le jeu est en Series S, ses shaders de Series X doivent être prêts aussi : le launcher le dit avant la mesure.

## Pendant la mesure

> [!WARNING]
> N'ouvrez pas de menu et ne changez pas de fenêtre : un écran en fondu arrête la mesure.

- **Mesures** montre la mesure en cours tout en haut : les zones faites et celle en cours, les images rendues en ce moment et celles de plus de 100 ms. Le bouton vert au-dessus dit combien de temps il reste. Le jeu montre aussi sa progression, sauf avec **Sans panneau**.
- Quand le jeu attend quelque chose que le benchmark ne peut pas faire, une ligne en ambre dit quoi, avec **Passer au jeu**.
- Vos mods et script hooks sont désactivés pendant la mesure et reviennent à la partie suivante. Les programmes qui s'injectent d'eux-mêmes (un trainer, un overlay, un ScriptHook lancé à part) restent : fermez-les avant. Voir [Mods](mods.fr.md).
- **Arrêter le jeu** met fin à la mesure. Dans une série, les mesures terminées sont gardées et celle en cours est abandonnée.

## Mesures

**Mesures** liste celles de ce PC, la plus récente en premier, avec le graphique de celles qui ont les paramètres de la dernière.

- Les mesures d'un même jour, aux mêmes paramètres, avec la même version, la même carte et le même pilote, sont groupées, avec leur moyenne et leur écart. Un signe ambre marque un groupe dont les mesures sont trop différentes pour que la moyenne soit fiable.
- Une série, une comparaison de paramètres et les balayages de la [ligne de commande](cli.fr.md) et des agents IA sont aussi des groupes. Cliquez sur le titre d'un groupe pour l'ouvrir.
- Cochez deux mesures, puis **Comparer les deux**.
- Les mesures interrompues restent cachées jusqu'à **Afficher les interrompues**.
- Le menu à côté de **Lancer le benchmark** exporte toutes les mesures (CSV) et ouvre leur dossier.

## Une mesure

| Chiffre | Sens |
| --- | --- |
| **FPS rendus** | les images rendues par seconde : celles du jeu et celles de [Indica Flow](f10-graphics.fr.md) |
| **FPS affichés** | avec la génération d'images, les images montrées par seconde |
| **Régularité des images** | avec la génération d'images ou Indica Flow, si les images arrivent à intervalles égaux, [plus bas](#régularité-des-images) |
| **1 % low**, **0,1 % low** | la fréquence des images rendues les plus lentes, celles de Indica Flow comprises |
| **Images de plus de 100 ms** | les saccades que l'on voit, avec la plus longue |

Avec Indica Flow, la carte graphique redessine la scène du jeu, un demi-pas plus loin ; elle n'invente pas une image à partir de deux autres, comme la génération d'images. Le jeu garde son propre rythme : 80 FPS dont 40 par Indica Flow, c'est un jeu qui tourne à 40. **Indica Flow dans F9**, dans les paramètres du [panneau](f10-overlay.fr.md), montre sa part ici aussi : sous le chiffre, dans la liste, dans Comparer et dans le résumé copié. L'export et les fichiers de résultats la donnent toujours.

Sous **FPS rendus**, l'écart avec la mesure précédente aux mêmes paramètres, avec la même version, la même carte et le même pilote, ou « comme la précédente » quand il est plus petit que l'écart entre deux mesures identiques (1 % après un tour de chauffe, 3 % sans lui).

**Temps par image** montre chaque zone, avec ses FPS et ce qui les limitait : la carte graphique, le processeur, la VRAM, la mémoire vive (RAM) ou la limite de FPS. Pointez la courbe pour la lire. **Paramètres** et **Conditions** disent avec quoi la mesure a été faite : parcours, version, pilote, fréquence du GPU, pic de mémoire vidéo, autres programmes, mode d'alimentation. La fréquence du GPU ne se lit que sur les cartes NVIDIA ; ce qui ne se lit pas est laissé de côté.

Une ligne avertit quand les shaders n'étaient pas prêts, quand certains ont été compilés pendant la mesure, ou quand le pilote ou d'autres programmes étaient occupés : refaites-la.

Le p95 et le p99 des temps par image sont dans le résumé copié et dans l'export. Quand Indica Flow a tourné, l'export donne les deux : `fps_mean` pour les images du jeu, `rendered_fps` pour toutes.

**Copier le résumé** et **Ouvrir le dossier de la mesure** sont dans le menu de la mesure. La note est sous la mesure et se change à tout moment ; une série ou une comparaison a une seule note pour toutes ses mesures.

## Régularité des images

Avec la génération d'images, un grand nombre d'images affichées dit peu si elles arrivent deux par deux. La mesure dit donc si elles arrivent à intervalles égaux, en pourcentage.

- Les images sont lues par groupes : une image rendue et les images générées avant elle. Pour chaque place dans le groupe, le lanceur prend l'intervalle médian depuis l'image d'avant.
- Le pourcentage est le plus petit de ces intervalles face au plus grand : 100 % quand ils sont tous égaux.
- Une image qui arrive moins d'un demi-pas après la précédente est **trop rapprochée** : l'écran montre à peine la première des deux.
- Le chiffre est en ambre sous 75 %, ou quand 15 % des images ou plus sont trop rapprochées.

Le plus petit et le plus grand de ces intervalles sont sous le chiffre.

> [!NOTE]
> Les temps sont ceux où les images sont remises à Windows pour l'affichage. Le pilote et l'écran peuvent encore les déplacer un peu. Aucun chiffre quand trop peu d'images ont été générées, ou quand le générateur affiche lui-même les siennes (FSR, XeSS) : on ne connaît alors pas leurs temps.

## Comparer deux mesures

**Comparer** met deux mesures complètes côte à côte, A et B, avec l'écart de chaque chiffre, en points pour la régularité : en vert ou en rouge quand il est réel, en gris quand il est plus petit que l'écart entre deux mesures identiques. Dessous, ce qui change (paramètres, résolution vraiment calculée, pilote, version, note), puis chaque zone. Quand Indica Flow ne tournait que dans l'une des deux, il est parmi ce qui change ; avec **Indica Flow dans F9**, une ligne dit laquelle.

Une mesure faite par une version qui ne notait pas tous les paramètres n'est jamais dite aux mêmes paramètres qu'une autre : Comparer dit qu'une partie est inconnue, et elle n'est pas groupée.

Quand les deux mesures ont des captures d'écran des mêmes endroits, elles suivent par paires. **Comparer à l'aveugle** en montre deux, à gauche et à droite dans un ordre tiré au sort, et demande laquelle vous préférez ; les paramètres s'affichent après la réponse. Les votes sont gardés avec les deux mesures, et Comparer les compte.

## Comparer des paramètres

1. **Comparer des paramètres…**, dans **Comparer**, prend 2 à 4 configurations. La première est la vôtre.
2. Pour chacune, choisissez la mise à l'échelle, la génération d'images, le ray tracing et la résolution de sortie.
3. **Zones** : **2 zones**, assez pour départager des paramètres, ou toutes.
4. **Lancer la comparaison**. Le lanceur relance le jeu pour chaque configuration.
5. Le résultat les classe sur les images rendues ; les images affichées avec la génération sont à côté, et celles de Indica Flow avec **Indica Flow dans F9**.
6. **Appliquer** écrit une configuration dans les paramètres du jeu. D'ici là, les vôtres ne changent pas.

## Captures d'écran

Au premier passage mesuré de chaque zone, le moteur prend une capture au quart du vol (midi) et aux trois quarts (nuit) : au même endroit sur chaque PC et dans chaque version. Un clic l'agrandit ; **Ouvrir dans la visionneuse** la passe à Windows.

Elles restent dans le dossier de la mesure (`shots\`), et ne partent jamais dans un rapport. Au-delà de 100 mesures ou de 2 Go, le lanceur efface à son démarrage les plus anciennes, captures comprises, jamais une mesure des sept derniers jours : copiez le dossier de celle que vous voulez garder.

## Parties

**Parties** liste les dernières : leur début, leurs paramètres, leur fin et leur durée. **Journal** ouvre le journal du jeu en cours, ou de la dernière partie.

## Vos résultats restent sur ce PC

Rien n'est envoyé, pas même automatiquement. Chaque mesure garde ses fichiers dans `%APPDATA%\Indica\benchmarks\<date>`. Pour partager un résultat, utilisez **Copier le résumé**, **Exporter (CSV)**, ou **Signaler un problème** dans Aide, dont l'élément **Dernière mesure du benchmark** contient les journaux et les résultats de la mesure, et joignez vous-même le fichier à votre message.

## Quand une mesure s'arrête

La mesure dit ce qui s'est passé, où (avant le monde ouvert, pendant le tour de chauffe, ou dans une zone) et quoi faire ; quand le benchmark l'arrête, il donne aussi son code, pour un rapport. Les zones mesurées avant l'arrêt sont données à titre indicatif.

| Message | Que faire |
| --- | --- |
| Le jeu s'est figé … s : le benchmark a perdu sa route et arrêté la mesure | relancez : ce qui a été préparé est gardé, la mesure suivante passe en général. Si elle s'arrête encore dans la même zone, ce PC y est trop lent : baissez les paramètres graphiques |
| Le jeu s'est figé à un point de mesure : la mesure ne compte pas | relancez |
| Le benchmark a arrêté la mesure | suivez la ligne en dessous : libérez de la place sur le disque, ou relancez ; si cela revient au même endroit, enregistrez un rapport |
| Le moteur n'a pas chargé le monde assez vite : le benchmark a arrêté la mesure | une limite du moteur à cette vitesse, le plus souvent sur le trajet rapide, pas un plantage : relancez, ou baissez les paramètres graphiques |
| Le module du benchmark n'a pas pu se préparer | réinstallez Indica ; si cela revient, enregistrez un rapport |
| Jeu figé : aucune image pendant 12 s / Vol bloqué / Parcours bloqué | le jeu a été arrêté : relancez ; si cela revient au même endroit, enregistrez un rapport |
| Le jeu n'a pas atteint le monde ouvert en 5 minutes | de même |
| Mesure arrêtée avant la fin | relancez pour une mesure complète |
| Données des images illisibles : pas de résultat | relancez ; si cela revient, enregistrez un rapport |
| La sauvegarde du jeu a échoué : son écran d'erreur couvre l'image | un programme surveille sans doute le dossier (synchronisation, antivirus) : excluez `%APPDATA%\Indica\benchmarks`, puis relancez |
| Le jeu s'est fermé avant la fin | relancez et laissez le jeu ouvert : il se ferme seul à la fin |
| Le jeu a planté | enregistrez le rapport d'erreur qui s'ouvre, puis relancez |
| Le hook du benchmark n'a pas pu démarrer | le hook ne s'est pas chargé dans le jeu en 90 s, ou le moteur l'a refusé : fermez tout programme qui s'injecte dans les jeux (un trainer, un overlay, un ScriptHook lancé à part), puis relancez le benchmark. Le détail est dans le dossier de la mesure |

Pour le rapport lui-même : [Journaux et rapports de plantage](crash-reports.fr.md).
