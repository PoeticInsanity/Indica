# Benchmark et résultats

`Docs / Benchmark et résultats`

Tout ce que le lanceur mesure est dans l'onglet **Performances** de la page d'un jeu : les chiffres du jeu en cours, le benchmark et ses mesures, deux mesures côte à côte, et les parties passées.

**Sur cette page :** [En direct](#en-direct) · [Le benchmark](#le-benchmark) · [Lancer une mesure](#lancer-une-mesure) · [Pendant la mesure](#pendant-la-mesure) · [Mesures](#mesures) · [Une mesure](#une-mesure) · [Régularité des images](#régularité-des-images) · [Comparer deux mesures](#comparer-deux-mesures) · [Comparer des paramètres](#comparer-des-paramètres) · [Captures](#captures) · [Parties](#parties) · [Vos résultats restent sur ce PC](#vos-résultats-restent-sur-ce-pc) · [Quand une mesure s'arrête](#quand-une-mesure-sarrête)

## En direct

**En direct** passe en premier quand le jeu tourne, et n'existe qu'à ce moment-là. Il montre dans la fenêtre du lanceur les chiffres du panneau en jeu, pour un second écran : la fréquence d'images, le graphique des temps d'image sur la dernière minute ou les dix dernières, et ce que font le processeur, la carte graphique et leur mémoire. Ce qui retient la fréquence d'images est en orange. Les 1 % et 0,1 % bas portent sur les mille dernières images, dix secondes au moins.

Le panneau en jeu n'a pas besoin d'être affiché. Le jeu n'envoie ces chiffres que lorsque cette vue est à l'écran : rien n'est calculé quand l'onglet est caché ou la fenêtre réduite. Pendant un benchmark, la carte de la mesure la remplace. Un jeu lancé avant une mise à jour de Coroq peut ne pas envoyer ses chiffres : la vue le dit alors, et F9 les affiche dans le jeu.

## Le benchmark

Créé par enzo_frnt et son équipe (licence GPL-3.0), adapté pour Coroq. Une caméra scriptée survole six zones, à midi puis à 22 h, les mêmes sur chaque PC : Route des îles, Centre-ville, Côte, Route du port, Maison et Trajet rapide. Chaque mesure démarre une nouvelle partie, directement dans le monde ouvert : aucune sauvegarde n'est utilisée, et les vôtres ne sont jamais lues. À la fin, le jeu se ferme seul et la mesure s'ouvre dans l'onglet.

Préparez d'abord les shaders du jeu. Une mesure lancée avant qu'ils soient prêts compte les saccades des shaders préparés en route : le lanceur le dit, propose de les préparer puis de lancer la mesure tout seul, et marque une mesure lancée quand même. Une mesure marquée n'est jamais comparée aux mesures préparées.

## Lancer une mesure

**Lancer le benchmark**, dans l'onglet **Performances**, ouvre les choix.

| Paramètre | Choix | Effet |
| --- | --- | --- |
| **Paramètres** | **Les vôtres**, **Carte à fond**, **Processeur à fond** | les paramètres du jeu pendant la mesure, plus bas |
| **Mesures** | 1, 2, 3, 4, 5, 10 | le parcours refait autant de fois dans la même partie ; la série donne la moyenne et l'écart |
| **Tour d'essai** | désactivé par défaut | un tour sans mesure d'abord : des résultats plus stables. Sans lui, deux mesures peuvent s'écarter de 3 % |
| **Sans panneau** | activé ou non | rien n'est dessiné sur les images mesurées ; la progression reste dans le lanceur |
| **Note** | texte libre, 500 caractères | un overclocking, un undervolting, ce qui tournait à côté du jeu |

La durée vient des mesures précédentes de ce PC dès qu'il en a. Une ligne avertit quand d'autres programmes occupent plus de 15 % du processeur : fermez-les d'abord.

| Paramètres | Ce que la mesure utilise |
| --- | --- |
| **Les vôtres** | les paramètres du jeu tels que vous les avez faits |
| **Carte à fond** | les mêmes sur chaque PC : 4K native, lancer de rayons là où la carte le permet, ni mise à l'échelle ni limite d'images |
| **Processeur à fond** | les mêmes sur chaque PC : 1280 × 720, mise à l'échelle en Performance (DLSS sur une carte RTX, FSR sinon), lancer de rayons coupé, sans limite d'images |

**Carte à fond** et **Processeur à fond** tournent en Series X, sans génération d'images, Reflex coupé, sur une copie de vos paramètres : les vôtres reviennent à la partie suivante. Si le jeu est en Series S, ses shaders de Series X doivent être prêts aussi : le launcher le dit avant la mesure.

## Pendant la mesure

> [!WARNING]
> N'ouvrez pas de menu et ne changez pas de fenêtre : un écran en fondu arrête la mesure.

- **Mesures** montre la mesure en cours tout en haut : les zones faites et celle en cours, les images rendues en ce moment et celles de plus de 100 ms. Le bouton vert au-dessus dit combien de temps il reste. Le jeu montre aussi sa progression, sauf avec **Sans panneau**.
- Quand le jeu attend quelque chose que le benchmark ne peut pas faire, une ligne en ambre dit quoi, avec **Passer au jeu**.
- Vos mods et script hooks sont mis de côté pendant la mesure et reviennent à la partie suivante. Les programmes qui s'injectent d'eux-mêmes (un trainer, un overlay, un ScriptHook lancé à part) restent : fermez-les avant. Voir [Mods](mods.fr.md).
- **Arrêter le jeu** met fin à la mesure. Dans une série, les mesures terminées sont gardées et celle en cours est abandonnée.

## Mesures

**Mesures** liste celles de ce PC, la plus récente en premier, avec le graphique de celles qui ont les paramètres de la dernière.

- Les mesures d'un même jour, aux mêmes paramètres, avec la même carte et le même pilote, sont groupées, avec leur moyenne et leur écart. Un signe ambre marque un groupe dont les mesures sont trop différentes pour que la moyenne dise quelque chose.
- Une série, une comparaison de paramètres et les balayages de la [ligne de commande](cli.fr.md) et des agents IA sont aussi des groupes. Cliquez sur le titre d'un groupe pour l'ouvrir.
- Cochez deux mesures, puis **Comparer les deux**.
- Les mesures interrompues restent cachées jusqu'à **Afficher les interrompues**.
- Le menu à côté de **Lancer le benchmark** exporte toutes les mesures (CSV) et ouvre leur dossier.

## Une mesure

| Chiffre | Sens |
| --- | --- |
| **Images rendues** | les images calculées par le jeu lui-même, par seconde |
| **Images affichées** | avec la génération d'images, les images montrées par seconde |
| **Régularité** | avec la génération d'images, si elles arrivent à intervalles égaux, [plus bas](#régularité-des-images) |
| **1 % bas**, **0,1 % bas** | la fréquence des images les plus lentes |
| **Images de plus de 100 ms** | les à-coups que l'on voit, avec le plus long |

Sous **Images rendues**, l'écart avec la mesure précédente aux mêmes paramètres, avec la même carte et le même pilote, ou « comme la précédente » quand il est plus petit que l'écart entre deux mesures identiques (1 % après un tour d'essai, 3 % sans lui).

**Temps d'image** dessine chaque zone, avec sa fréquence d'images et ce qui la retenait : la carte graphique, le processeur, une mémoire ou la limite d'images. Pointez la courbe pour la lire. **Paramètres** et **Conditions** disent avec quoi la mesure a été faite : parcours, version, pilote, fréquence de la carte, pic de mémoire vidéo, autres programmes, mode d'alimentation. La fréquence de la carte ne se lit que sur les cartes NVIDIA ; ce qui ne se lit pas est laissé de côté.

Une ligne avertit quand les shaders n'étaient pas prêts, quand certains ont été préparés pendant la mesure, ou quand le pilote ou d'autres programmes étaient occupés : refaites-la.

Le p95 et le p99 des temps d'image sont dans le résumé copié et dans l'export.

**Copier le résumé** et **Ouvrir le dossier de la mesure** sont dans le menu de la mesure. La note est sous la mesure et se change à tout moment ; une série ou une comparaison a une seule note pour toutes ses mesures.

## Régularité des images

Avec la génération d'images, un grand nombre d'images affichées dit peu si elles arrivent deux par deux. La mesure dit donc si elles arrivent à intervalles égaux, en pourcentage.

- Les images sont lues par groupes : une image rendue et les images générées avant elle. Pour chaque place dans le groupe, le lanceur prend l'intervalle médian depuis l'image d'avant.
- Le pourcentage est le plus petit de ces intervalles face au plus grand : 100 % quand ils sont tous égaux.
- Une image qui arrive moins d'un demi-pas après la précédente est **collée** : l'écran montre à peine la première des deux.
- Le chiffre est en ambre sous 75 %, ou quand 15 % des images ou plus sont collées.

Le plus petit et le plus grand de ces intervalles sont sous le chiffre.

> [!NOTE]
> Les temps sont ceux où les images sont remises à Windows pour l'affichage. Le pilote et l'écran peuvent encore les déplacer un peu. Aucun chiffre quand trop peu d'images ont été générées, ou quand le générateur affiche lui-même les siennes (FSR, XeSS) : on ne connaît alors pas leurs temps.

## Comparer deux mesures

**Comparer** met deux mesures complètes côte à côte, A et B, avec l'écart de chaque chiffre, en points pour la régularité : en vert ou en rouge quand il est réel, en gris quand il est plus petit que l'écart entre deux mesures identiques. Dessous, ce qui change (paramètres, pilote, version, note), puis chaque zone.

Quand les deux mesures ont des captures des mêmes endroits, elles suivent par paires. **Comparer à l'aveugle** en montre deux, à gauche et à droite dans un ordre tiré au sort, et demande laquelle vous préférez ; les paramètres s'affichent après la réponse. Les votes sont gardés avec les deux mesures, et Comparer les compte.

## Comparer des paramètres

1. **Comparer des paramètres…**, dans **Comparer**, prend 2 à 4 configurations. La première est la vôtre.
2. Pour chacune, choisissez la mise à l'échelle, la génération d'images, le lancer de rayons et la résolution de sortie.
3. **Zones** : **2 zones**, assez pour départager des paramètres, ou toutes.
4. **Lancer la comparaison**. Le lanceur relance le jeu pour chaque configuration.
5. Le résultat les classe sur les images rendues par le jeu ; les images affichées avec la génération sont à côté.
6. **Appliquer** écrit une configuration dans les paramètres du jeu. D'ici là, les vôtres ne changent pas.

## Captures

Au premier passage mesuré de chaque zone, le moteur prend une capture au quart du vol (midi) et aux trois quarts (nuit) : au même endroit sur chaque PC et dans chaque version. Un clic l'agrandit ; **Ouvrir dans la visionneuse** la passe à Windows.

Elles restent dans le dossier de la mesure (`shots\`), ne partent jamais dans un rapport, et le lanceur ne les efface jamais.

## Parties

**Parties** liste les dernières : leur début, leurs paramètres, leur fin et leur durée. **Journal** ouvre le journal du jeu en cours, ou de la dernière partie.

## Vos résultats restent sur ce PC

Rien n'est envoyé, pas même automatiquement. Chaque mesure garde ses fichiers dans `%APPDATA%\Coroq\benchmarks\<date>`. Pour partager un résultat, utilisez **Copier le résumé**, **Exporter (CSV)**, ou **Signaler un problème** dans Aide, dont l'élément **Dernière mesure du benchmark** contient les journaux et les résultats de la mesure, et joignez vous-même le fichier à votre message.

## Quand une mesure s'arrête

La mesure dit ce qui s'est passé, où (avant le monde ouvert, pendant le tour d'essai, ou dans une zone) et quoi faire ; quand le benchmark l'arrête, il donne aussi son code, pour un rapport. Les zones mesurées avant l'arrêt sont données à titre indicatif.

| Message | Que faire |
| --- | --- |
| Le jeu s'est figé … s : le benchmark a perdu sa route et arrêté la mesure | relancez : ce qui a été préparé est gardé, la mesure suivante passe en général. Si elle s'arrête encore dans la même zone, ce PC y est trop lent : baissez les paramètres graphiques |
| Le jeu s'est figé à un point de mesure : le benchmark refuse la mesure | relancez |
| Le benchmark a arrêté la mesure | suivez la ligne en dessous : libérez de la place sur le disque, ou relancez ; si cela revient au même endroit, enregistrez un rapport |
| Le moteur n'a pas chargé le monde assez vite : le benchmark a arrêté la mesure | une limite du moteur à cette vitesse, le plus souvent sur le trajet rapide, pas un plantage : relancez, ou baissez les paramètres graphiques |
| Le module du benchmark n'a pas pu se préparer | réinstallez Coroq ; si cela revient, enregistrez un rapport |
| Jeu figé : aucune image pendant 12 s / Vol bloqué / Parcours bloqué | le jeu a été arrêté : relancez ; si cela revient au même endroit, enregistrez un rapport |
| Le jeu n'a pas atteint le monde ouvert en 5 minutes | de même |
| Mesure arrêtée avant la fin | relancez pour une mesure complète |
| Images de la mesure illisibles : pas de résultat | relancez ; si cela revient, enregistrez un rapport |
| La sauvegarde du jeu a échoué : son écran d'erreur couvre l'image | un programme surveille sans doute le dossier (synchronisation, antivirus) : excluez `%APPDATA%\Coroq\benchmarks`, puis relancez |
| Le jeu s'est fermé avant la fin | relancez et laissez le jeu ouvert : il se ferme seul à la fin |
| Le jeu s'est arrêté sur une erreur | enregistrez le rapport d'erreur qui s'ouvre, puis relancez |
| Le hook du benchmark n'a pas pu démarrer | le hook ne s'est pas chargé dans le jeu en 90 s, ou le moteur l'a refusé : fermez tout programme qui s'injecte dans les jeux (un trainer, un overlay, un ScriptHook lancé à part), puis relancez le benchmark. Le détail est dans le dossier de la mesure |

Pour le rapport lui-même : [Journaux et rapports de plantage](crash-reports.fr.md).
