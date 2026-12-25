# Dépannage

`Docs / Aide / Dépannage`

Le jeu s'arrête, se fige, montre des points orange, manque de mémoire ou ne trouve pas vos sauvegardes : ce que cela veut dire et quoi faire.

**Sur cette page :** [Le jeu s'arrête avec le code 4](#le-jeu-s-arrête-avec-le-code-4) · [Le jeu s'arrête dans le pilote NVIDIA](#le-jeu-s-arrête-dans-le-pilote-nvidia) · [« Le jeu s'est figé, puis s'est arrêté de lui-même »](#le-jeu-s-est-figé-puis-s-est-arrêté-de-lui-même) · [Des points orange la nuit](#des-points-orange-la-nuit) · [La carte graphique se remplit](#la-carte-graphique-se-remplit) · [Les PC de 16 Go de mémoire](#les-pc-de-16-go-de-mémoire) · [Pilote graphique](#pilote-graphique) · [« Ce PC ne peut pas lancer le jeu »](#ce-pc-ne-peut-pas-lancer-le-jeu) · [La préparation des shaders s'arrête](#la-préparation-des-shaders-s-arrête) · [Vos sauvegardes n'apparaissent pas](#vos-sauvegardes-n-apparaissent-pas) · [Un fichier de Indica est absent ou endommagé](#un-fichier-de-indica-est-absent-ou-endommagé) · [La fenêtre du lanceur devient noire ou grise](#la-fenêtre-du-lanceur-devient-noire-ou-grise) · [Variables du menu en jeu](#variables-du-menu-en-jeu)

Chaque section part de ce que vous voyez. Pour enregistrer ce qui s'est passé dans un rapport à partager : [Journaux et rapports de plantage](crash-reports.fr.md).

## Le jeu s'arrête avec le code 4

**La carte graphique a planté ou son pilote a redémarré.** Le jeu n'a plus accès à la carte et ne peut pas continuer. Avec un code propre à Windows au lieu du code 4, la fenêtre dit **la carte graphique a cessé de répondre (pilote réinitialisé ou carte perdue).**
Dans `engine.log`, cet arrêt s'écrit `gpu.device-lost` ; `coroq-cli explain gpu.device-lost` dit la même chose.

1. Rejouez. La partie qui suit un tel plantage enregistre d'elle-même, une fois, le diagnostic détaillé de la carte ; son rapport dit alors ce que faisait la carte.
2. Si le jeu s'arrête encore, enregistrez le rapport depuis cette fenêtre : voir [Signaler un problème](crash-reports.fr.md#signaler-un-problème). Son résumé du système contient les événements de Windows autour du plantage.
3. Si la vérification du PC dit que le pilote est ancien, mettez-le à jour. Sur une carte NVIDIA, **Réparer** aide aussi : voir [Pilote graphique](#pilote-graphique).

> [!NOTE]
> **Diagnostic détaillé de la carte** (Paramètres › Confidentialité, désactivé par défaut) l'enregistre à la prochaine partie, une fois. C'est plus lent : ne l'activez que si on vous le demande.

## Le jeu s'arrête dans le pilote NVIDIA

La fenêtre dit **Le plantage s'est produit dans le pilote NVIDIA.**, et le rapport de plantage nomme `nvwgf2umx.dll` alors que la génération d'images est désactivée. Cela peut arriver pendant que le pilote recompile des shaders en arrière-plan, en pleine partie. Avec la génération d'images activée, la fenêtre conseille d'abord une partie sans elle.

1. Mettez le pilote à jour : voir [Pilote graphique](#pilote-graphique).
2. Si cela se reproduit, activez le **Mode développeur** dans Windows. **Ouvrir les paramètres de Windows**, dans la même fenêtre, ouvre la bonne page ; à la main, cherchez « développeur » dans les Paramètres de Windows.
3. Relancez le jeu.

Cela aide parce que le moteur demande à Windows de suspendre ce travail tant que le monde du jeu est à l'écran, et que Windows ne l'accorde qu'en Mode développeur. Sans lui, `engine.log` dit « the device refuses its hold (0x887a002d …) ».

> [!NOTE]
> Indica n'active jamais ce mode : c'est vous qui choisissez. Il peut coûter quelques FPS, car le pilote n'améliore plus ses shaders pendant le jeu. Windows prévient aussi que ce mode permet d'installer des applications de toute provenance : s'il ne change rien chez vous, désactivez-le sur la même page.

## « Le jeu s'est figé, puis s'est arrêté de lui-même »

L'image s'est figée, aucune autre n'a suivi, et le chien de garde du jeu l'a arrêté. Le rapport de plantage nomme une violation d'accès à ce moment : c'est ainsi que le chien de garde arrête le jeu, pas ce qui l'a figé.

- Pendant un benchmark, la fenêtre ajoute **Le jeu s'est figé pendant un déplacement du benchmark entre deux zones.** Relancez le benchmark : ce qui a été préparé est gardé, la mesure suivante passe en général.
- En partie, relancez, puis enregistrez le rapport avec ce que vous faisiez.

## Des points orange la nuit

Des points orange vifs apparaissent autour des lumières la nuit. Une cause connue est **Mémoire partagée des surfaces** (F10 › Graphismes › Mémoire), qui économise de la mémoire vidéo en la faisant partager entre surfaces de rendu.

| Carte | **Auto** | Que faire |
| --- | --- | --- |
| 12 Go ou moins | partage quand le ray tracing est activé et que la carte a moins de 12 Go de VRAM utilisable (moins de 10 Go avec FSR Ray Regeneration) | si des points apparaissent : F10 › Graphismes › Mémoire › Mémoire partagée des surfaces › **Désactivé** |
| 16 Go ou plus | ne partage pas | laissez **Auto** |

- Le paramètre s'applique au prochain démarrage du jeu.
- **Désactivé** prend plus de mémoire vidéo : surveillez la ligne VRAM du panneau de performances (F9).
- Le lanceur a la même ligne : page du jeu › **Paramètres du jeu** › **Graphismes** › **Mémoire**.
- Si vous choisissez **Activé** avec une carte de 16 Go ou plus, le lanceur avertit en ambre : « Avec 16 Go de VRAM ou plus, “Activé” peut laisser des points orange la nuit : Auto suffit. »
- Si des points restent avec **Désactivé**, signalez-le avec le lieu et l'heure du jeu.

## La carte graphique se remplit

Textures en retard, saccades et images de plus de 100 ms, avec la ligne VRAM de F9 proche du total de la carte. Le plus souvent sur les cartes de 8 Go.

- Sous 12 Go de mémoire vidéo, le lanceur conseille le profil Series S, avec des textures moins détaillées sur les cartes qui en ont besoin. Voir [Console et mémoire de streaming](recommendations.fr.md#console-et-mémoire-de-streaming).
- **Détail des textures** (F10 › Paramètres rapides, ou Graphismes) : un ou deux niveaux en moins libèrent de la mémoire vidéo tout de suite.
- **Mémoire de streaming** (Paramètres du jeu › Graphismes › Mémoire) : à baisser si la carte se remplit ; elle s'applique au prochain lancement. En Series S, elle ne descend jamais sous 3 500 Mo.
- **VRAM pour le jeu**, à côté : à baisser si d'autres programmes utilisent aussi la carte graphique.
- Sans Resizable BAR, la recommandation du lanceur baisse d'un niveau la mémoire de streaming, le détail des textures ou les deux sur certaines cartes (la vérification du PC dit lesquels) : activez-le dans le BIOS (elle dit comment).
- Laissez **Mémoire partagée des surfaces** sur **Auto**, sauf si des points orange apparaissent.

Les valeurs que le lanceur choisit pour chaque carte : [Paramètres conseillés](recommendations.fr.md).

## Les PC de 16 Go de mémoire

Les vérifications de ce PC (Paramètres › Ce PC, et Aide) ont deux lignes pour eux.

- **Mémoire vive (RAM)** : sous 16 Go, « Peu de mémoire. 16 Go de RAM sont recommandés. »
- **Mémoire pour le jeu** : « 34 Go nécessaires, gérés par Windows », ou ce qui est libre quand le fichier d'échange a une taille fixe ou ne peut pas assez grandir. Le chiffre compte la RAM et le fichier d'échange ensemble. Il vient des plus grosses parties mesurées avec une carte de 16 Go.

Quand Windows n'a plus de mémoire à donner, le jeu s'arrête, souvent pendant un chargement (code de sortie 6). Fermez les applications inutilisées et laissez Windows gérer le fichier d'échange : la ligne a un bouton pour cela quand la taille est fixe. À la main : Démarrer › tapez « Afficher les paramètres avancés du système » › Performances : Paramètres › Avancé › Mémoire virtuelle : Modifier › « Gestion automatique du fichier d'échange pour les lecteurs », puis redémarrez le PC. Même géré par Windows, le fichier d'échange a besoin de place sur son disque, le plus souvent C:. Si ce disque est presque plein, le jeu peut encore manquer de mémoire : la ligne indique alors combien de Go libérer.

Avant **Jouer**, la même vérification affiche « Pas assez de mémoire pour lancer le jeu », avec ce qu'il faut et ce qui est libre, **Jouer quand même** et un bouton selon la cause, comme **Laisser Windows le gérer** ou **Libérer de l'espace**. Elle ne redemande plus tant que le lanceur reste ouvert.

## Pilote graphique

- **Pilote graphique**, dans la vérification du PC, donne la version et sa date. Un pilote NVIDIA s'affiche comme NVIDIA le publie (621.14, pas le 32.0.16.2114 de Windows). Un pilote de plus d'un an reçoit « Ce pilote date de … » : installez le dernier pilote du fabricant de la carte.
- Après une mise à jour du pilote, le lanceur affiche **Pilote graphique mis à jour** : les shaders préparés pour le pilote précédent ne servent plus. Il les prépare de nouveau en arrière-plan, ou dit combien de jeux sont à préparer, avec **Préparer**.
- Sur une carte NVIDIA, le profil de Indica est vérifié avant chaque partie et réappliqué s'il manque ou a changé. Si le moteur est rangé dans un autre profil NVIDIA, le lanceur demande **Remettre le moteur dans le profil de Indica ?**
- **Réparer** (Paramètres › Ce PC › **Réparer les paramètres NVIDIA**) réapplique le profil, met de côté les caches du pilote trop gros ou périmés, et propose de retirer les restes d'anciennes installations. Les sauvegardes ne sont jamais touchées.
- **Cache du pilote NVIDIA** › **Vider…** (Paramètres › Shaders et stockage, cartes NVIDIA) supprime le cache du pilote pour le moteur ; le pilote en recrée un au prochain lancement du jeu, qui prend plus longtemps.

Le profil en détail : [Profil NVIDIA](nvidia-profile.fr.md).

## « Ce PC ne peut pas lancer le jeu »

Le moteur a vérifié le PC avant de démarrer le jeu et s'est arrêté (code de sortie 2). La fenêtre dit ce qui manque, sans **Rejouer** : cela ne change rien tant que la cause reste. Dans `engine.log`, l'arrêt s'écrit `host.windows-too-old` ou `host.gpu-unsupported`.

| Cause | Que faire |
| --- | --- |
| Windows antérieur à la build 19044 | le moteur ne démarre pas, ni pour jouer ni pour préparer les shaders : « Windows 10 21H2 (build 19044) ou plus récent requis ». Installez la dernière mise à jour de fonctionnalités avec Windows Update : Windows 10 21H2/22H2, LTSC 2021, ou Windows 11 |
| Carte graphique trop ancienne : « Fonctionnalités manquantes : … » | la carte n'a pas Direct3D 12 avec Shader Model 6.6, les barrières avancées ou Resource Binding Tier 3 : il faut une NVIDIA GTX série 10, une AMD Radeon RX série 5000, une Intel Arc ou plus récente. Mettez à jour le pilote graphique, puis regardez de nouveau Paramètres › Ce PC. Aucune mise à jour n'aide quand le launcher dit qu'aucun pilote n'ajoute ces fonctions : une AMD Radeon d'avant les RX 5000 (RX 400, RX 500, Vega) ou une puce graphique Intel d'avant Arc |

## La préparation des shaders s'arrête

- « La lecture des shaders du jeu s'est arrêtée (code …). »
- « Le moteur s'est arrêté deux fois pendant la préparation (… sur … faits). »

Préparez-les de nouveau : le travail fini est conservé. Si cela recommence, vérifiez que votre antivirus n'a pas bloqué `coroq-engine.exe` (Sécurité Windows › Historique de protection). Autorisez-le, restaurez-le s'il a été mis en quarantaine, puis relancez.

## Vos sauvegardes n'apparaissent pas

Indica garde vos sauvegardes dans `%LOCALAPPDATA%\Indica\data`, ou dans le dossier choisi dans Paramètres › Shaders et stockage. Une mise à jour ne les déplace pas et ne les efface pas, et une nouvelle version lit le même dossier, où que vous l'extrayiez.

1. Ouvrez la page du jeu, puis **Sauvegardes**. Les sauvegardes trouvées dans un autre programme, ou dans un ancien dossier, y sont proposées : **Importer…**.
2. Si rien n'est proposé : **Importer…** › **Un dossier…**, puis choisissez le dossier du programme ou son dossier `data`. **Des fichiers ou une archive…** prend un ZIP ou des fichiers seuls.
3. Si une de vos sauvegardes ici est plus récente, Indica montre l'avancement et la date des deux côtés, et vous choisissez. Avant de remplacer quoi que ce soit, il copie vos sauvegardes d'ici : elles sont dans **Copies**, sur la même page.

- « Windows ne trouve pas le disque … » : le disque qui contient vos sauvegardes n'est pas branché. Branchez-le et rouvrez Indica. Si vous prenez un autre dossier, vos sauvegardes restent sur ce disque, et Indica propose de les importer dès qu'il peut le lire.
- « Un autre programme utilise un de ces fichiers » : fermez ce programme, puis réessayez.
- « Ces dossiers se chevauchent », à l'ouverture de Indica : il a été installé ou extrait dans le dossier de vos sauvegardes. Mettez le programme dans un autre dossier, par exemple `D:\Jeux\Indica`, et ouvrez-le depuis là. Ne supprimez pas le dossier de vos sauvegardes.

## Un fichier de Indica est absent ou endommagé

Un antivirus, un disque plein ou une copie interrompue peuvent laisser Indica sans l'un de ses fichiers. Le lanceur le dit à son ouverture et sur la page du jeu, et propose **Réparer**.

- **Réparer** télécharge de nouveau la même version, la compare à son SHA-256 publié, puis ne remplace que les fichiers absents ou modifiés. Jeux, sauvegardes et paramètres restent. Rien n'est remplacé pendant une partie.
- Quand l'un des fichiers du lanceur lui-même a été remplacé, il propose de redémarrer.
- Si le serveur ne répond pas, ou ne propose plus cette version, téléchargez le dernier Indica Setup sur la page des versions (Releases) du dépôt de Indica, puis lancez-le. Pour une copie portable, téléchargez-y le dernier paquet et extrayez-le dans son dossier.
- Si le même fichier disparaît encore, votre antivirus le retire : restaurez-le et autorisez-y Indica (Sécurité Windows › Historique de protection).

**Windows ou un antivirus refuse de démarrer l'un de ces fichiers.** Ils ne sont pas signés. Le message nomme le fichier et la raison :

- « Le Contrôle intelligent des applications refuse les programmes non signés » : cette protection (Smart App Control), active sur certains PC sous Windows 11, n'admet pas d'exception pour un seul programme. Indica ne fonctionne donc que si elle est désactivée (Sécurité Windows › Contrôle des applications et du navigateur › Paramètres de Contrôle intelligent des applications). Elle protège tout le PC : le choix vous revient. Les mises à jour récentes de Windows permettent en général de la réactiver ensuite.
- « Votre antivirus a signalé … comme une menace » : autorisez le fichier dans votre antivirus, puis relancez Indica.
- « … est réglé pour s'exécuter en tant qu'administrateur » : clic droit sur le fichier › **Propriétés** › **Compatibilité**, puis décochez **Exécuter ce programme en tant qu'administrateur**. Indica n'a pas besoin de ces droits.

## La fenêtre du lanceur devient noire ou grise

Après une partie à court de VRAM, ou une réinitialisation du pilote, la fenêtre du lanceur peut cesser de s'afficher. Elle se rouvre d'elle-même sur la même page : tout de suite si rien ne tourne, sinon à la fin du jeu, du benchmark, des shaders ou du travail en cours.

- Pendant l'attente : « Le pilote graphique a redémarré : cette fenêtre ne s'affiche plus correctement. Elle se rouvrira d'elle-même à la fin de la tâche en cours. »
- Ensuite : « La fenêtre a été rouverte : le pilote graphique avait été réinitialisé. »
- Après une deuxième réinitialisation de suite, la fenêtre est affichée par le processeur au lieu de la carte graphique.

Si le jeu s'est aussi arrêté, voir [La carte graphique se remplit](#la-carte-graphique-se-remplit).

## Variables du menu en jeu

N'en définissez une que si l'assistance vous le demande. Ce sont des variables d'environnement de Windows : relancez le lanceur après en avoir défini une.

- `COROQ_F10_EXPAND=1` ouvre tous les volets.
- `COROQ_F10_APPLY=0` applique d'eux-mêmes les changements qui demandent une courte pause, 1,5 s après le dernier.
- `COROQ_CLI_WHILE_PLAYING=0` bloque les changements de paramètres et de touches faits avec `coroq-cli` pendant que le jeu tourne.
- `COROQ_F10_LISTS=0` remet les flèches sur les lignes de noms qui s'ouvrent en liste, comme le mode de mise à l'échelle.
- `COROQ_F10_SLIDE=0` fait sauter le repère de la colonne de gauche d'une page à l'autre au lieu de le faire glisser.
- `COROQ_F10_SECOND_PRESS=0` prend en compte le second appui d'un double clic même quand autre chose est venu sous la souris.
- `COROQ_RESTART_BY_QUIT=1` ajoute un bouton pour relancer au-dessus de **Quitter le jeu**.
- `COROQ_PANEL_BESIDE_MENU=0` affiche le menu par-dessus le panneau F9, où qu'il soit.
- `COROQ_PANEL_SMALL_BESIDE_MENU=0` masque le panneau F9 quand il est trop large pour tenir à côté de F10, au lieu d'y montrer sa vue simple.
