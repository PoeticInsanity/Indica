# Journaux et rapports de plantage

`Docs / Aide / Journaux et rapports de plantage`

Trouver les journaux, lire ce que dit le lanceur après un arrêt, et enregistrer un rapport à partager si vous le souhaitez.

**Sur cette page :** [Où sont les journaux](#où-sont-les-journaux) · [Ce que garde le lanceur](#ce-que-garde-le-lanceur) · [Fenêtre du journal](#fenêtre-du-journal) · [« Le jeu s'est arrêté de façon inattendue »](#le-jeu-s-est-arrêté-de-façon-inattendue) · [Le rapport de plantage](#le-rapport-de-plantage) · [Signaler un problème](#signaler-un-problème)

## Où sont les journaux

Tout est dans `%APPDATA%\Indica` : **Aide**, puis **Ouvrir** sous **Journaux**.

| Fichier | Contenu |
| --- | --- |
| `session.log` | la sortie du moteur pendant la dernière partie |
| `session-previous.log` | la même, pour la partie d'avant |
| `engine.log`, `engine.*.log` | le journal propre du moteur, et ceux des quatre parties précédentes |
| `launcher.log` | le lanceur : ses démarrages, les jeux lancés, ce qu'il a changé |
| `precompile.log`, `precompile-engine.log` | les shaders : ce qui a été préparé, et les messages du moteur |
| `crash-<date>.txt` | le rapport de plantage du moteur, un par arrêt anormal |
| `crash-<date>.dmp` | l'instantané mémoire de cet arrêt |
| `launcher-crash-<date>.txt` | le rapport de plantage du lanceur lui-même |
| `benchmarks\<date>\` | chaque mesure du benchmark, avec les journaux du benchmark |

Sauvegardes, caches et mods sont dans `%LOCALAPPDATA%\Indica`. En [mode portable](settings.fr.md#mode-portable), ces deux dossiers sont dans celui de Indica, sous `portable`.

> [!NOTE]
> Les 20 rapports de plantage les plus récents sont gardés, chacun avec son instantané ; les plus anciens sont effacés.

## Ce que garde le lanceur

Paramètres › **Confidentialité** décide de ce qui est écrit :

| Paramètre | Effet |
| --- | --- |
| **Journal de la partie** | garde les journaux des deux dernières parties, pour les rapports de plantage. Activé par défaut |
| **Fenêtre du journal** | s'ouvre à chaque partie. Désactivé par défaut ; **Ouvrir** l'affiche tout de suite |
| **Diagnostic détaillé de la carte** | en cas de plantage de la carte graphique, pour la prochaine partie seulement : le rapport dit alors ce qu'elle faisait. Plus lent ; désactivé par défaut |
| **Mesure du streaming des textures** | note chaque niveau de mip, de la demande au premier affichage. Désactivé par défaut |

**Journaux**, dans **Aide**, les rend :

| Ligne | Effet |
| --- | --- |
| **Dossier** | **Ouvrir** montre `%APPDATA%\Indica` |
| **Résumé de ce PC** | **Copier** prend la version, la carte, son pilote, les vérifications et la dernière partie, à coller dans un message : ni chemin, ni nom |
| **Diagnostic** | **Exporter…** enregistre tous les éléments ci-dessous dans un ZIP qui reste sur ce PC |

**Supprimer les journaux…** est dans Paramètres › **Shaders et stockage**, dans le menu de la ligne des journaux : les journaux et les rapports de plantage partent ; paramètres, sauvegardes et shaders restent.

Dans une invite de commandes, `Indica.exe --dump-logs [dossier]` enregistre le diagnostic sans ouvrir la fenêtre.

## Fenêtre du journal

Les lignes du moteur, en direct pendant une partie, dans le thème et la langue du lanceur.

- Chaque ligne : son heure locale, son niveau en couleur (Infos, Avertissements, Erreurs), sa source abrégée et son texte.
- Par défaut, l'essentiel : préparation des shaders, mods et script hooks chargés, paramètres appliqués, fenêtre et écran du jeu, avertissements et erreurs. **Détails techniques** ajoute les chiffres d'image de chaque seconde, chaque shader remplacé et le tableau de démarrage du moteur.
- Les filtres par niveau, la recherche (Ctrl+F), **Copier** (la sélection, sinon les lignes affichées), **Enregistrer…** (toutes les lignes, en texte), le dossier des journaux et **Suspendre le défilement**. Remonter dans la liste le suspend aussi.
- Son en-tête dit où en est la partie : **Préparation des shaders** N / M, **Démarrage…**, **En jeu**, **Arrêté (code N)** avec la raison.
- Hors partie, **Ouvrir** montre la dernière partie (`session.log`). **En jeu**, sur le bouton Jouer, l'ouvre en un clic.
- Une erreur l'ouvre d'elle-même : réduite tant que le jeu s'affiche, au premier plan quand la partie s'arrête sur une erreur.

Le journal brut reste dans `session.log`.

## « Le jeu s'est arrêté de façon inattendue »

Quand une partie se termine avec un code autre que 0, le lanceur ouvre une fenêtre.

- Le jeu, et sa durée.
- Ce qui s'est passé, en mots simples, puis ce qu'il faut faire. Si le jeu ne peut pas démarrer sur ce PC, la fenêtre dit pourquoi ; le bouton principal ouvre alors l'endroit où le régler, et **Signaler un problème** passe dans **Détails**.
- **Rejouer**, ou **Jouer une fois sans mods** quand des mods étaient chargés, et **Signaler un problème** : voir [Signaler un problème](#signaler-un-problème).
- Les sauvegardes d'avant la partie sont dans l'onglet **Sauvegardes** du jeu, sous **Copies**.
- Quand tout le PC s'est figé ou a redémarré, aucune fenêtre ne peut s'ouvrir. Le lanceur dit à son prochain démarrage que la dernière partie ne s'est pas terminée normalement, avec **Signaler un problème**. Si Windows est réglé pour ne jamais redémarrer une carte graphique qui ne répond plus (`TdrLevel` à 0), il le dit aussi : avec ce réglage, un tel arrêt fige tout le PC.
- **Détails** : le code de sortie, le module en cause quand il est connu, la phrase du moteur, le chemin du rapport de plantage et les dernières lignes de `session.log` ; **Ouvrir le rapport**, **Copier un résumé** (versions, cause, code, durée et derniers appels : ni chemin, ni nom), **Dossier des journaux**, **Vérifier ce PC**.

| Code de sortie | La cause |
| --- | --- |
| 0 | le jeu s'est fermé normalement. |
| 1 | le moteur n'a pas pu démarrer : un fichier ou un dossier manque, ou l'accès est refusé. |
| 2 | ce PC ou cette version de Windows n'a pas la configuration requise par le moteur. |
| 3 | le moteur a planté sur une erreur inattendue. |
| 4 | la carte graphique a planté ou son pilote a redémarré. |
| 5 | le jeu ne répondait plus et a été fermé. |
| 6 | le PC n'avait plus assez de mémoire (mémoire système ou mémoire vidéo). |

Les codes qui viennent de Windows plutôt que du moteur :

| Code | La cause |
| --- | --- |
| `0xC0000005`, `0xC00000FD` | le moteur s'est arrêté sur une erreur d'accès à la mémoire. |
| `0xC0000374` | Windows a trouvé un bloc abîmé dans la mémoire du jeu. Le module affiché est celui qui l'a trouvé, pas toujours celui qui l'a abîmé. |
| `0xC0000135`, `0xC0000142`, `0xC000007B` | une bibliothèque (DLL) manque ou n'a pas pu se charger. |
| `0xC000013A` | le jeu a été fermé par Windows ou un autre programme. |
| `0x887A0005`, `0x887A0006`, `0x887A0007`, `0x887A0020` | la carte graphique a cessé de répondre (pilote réinitialisé ou carte perdue). |

- Après `0xC0000374`, le lancement suivant surveille de lui-même la mémoire du jeu. Si un bloc est abîmé, un message nomme la bibliothèque à laquelle il appartient une fois le jeu fermé, avec **Signaler un problème**.
- Après un gel que le chien de garde du jeu a arrêté, la cause indique « le jeu s'est figé, puis s'est arrêté de lui-même. », quel que soit le code.
- Sur le code 2, le titre devient **Ce PC ne peut pas lancer le jeu**, avec ce qui manque et sans **Rejouer** : cela ne change rien tant que la cause reste.
- Quand le déblocage de la génération multiple a été coupé après l'arrêt, la fenêtre le dit, avec **Réactiver**. De même pour FSR 4 choisi sur une autre carte qu'une Radeon RX 9000 : le lanceur le remet sur Auto.

Que faire selon la cause : [Dépannage](troubleshooting.fr.md).

## Le rapport de plantage

**Ouvrir le rapport** ouvre `crash-<date>.txt`. Ses premières lignes :

```text
cause: crash|device-removed|hang|out-of-memory|unsupported|other
code: 0x…
engine: coroq <version> <commit>
console: series-x|series-s
time: <date et heure, UTC>
summary: <une phrase>
```

- `summary` est la phrase du moteur, en anglais. Quand un mod a agi sur le jeu, elle ajoute « A game mod was active: … ». Quand des DLL d'autres programmes étaient dans le jeu (un trainer, un overlay, un mod ou un script hook choisi par vous), elle ajoute « Third-party modules in the game: … » : l'arrêt peut venir d'eux.
- Après une ligne vide, le détail : la carte graphique et son pilote, le fil qui s'est arrêté, chaque module tiers et mod du jeu, l'exception, une courte pile d'appels, le script du jeu qui tournait (`script:`, par son numéro et sa position, les mêmes pour tous les joueurs), l'état de la génération d'images et du travail de fond du pilote, et les 200 dernières lignes du journal. Après `0xC0000374`, ce que chaque fil venait de demander au pilote graphique, à la place des lignes du journal.
- À côté, `crash-<date>.dmp`, un instantané mémoire de 24 Mo au plus. Il n'y en a pas pour une erreur de démarrage ni pour un PC sans la configuration requise.

Les mods qui provoquent des arrêts : [Mods](mods.fr.md).

## Signaler un problème

**Signaler un problème** est le bouton en haut d'**Aide**. La fenêtre « Le jeu s'est arrêté de façon inattendue » l'a aussi, comme chaque arrêt sous **Derniers problèmes**, dans Aide. **Exporter…**, sous **Journaux**, ouvre la même fenêtre avec tous les éléments et rien à décrire.

> [!NOTE]
> Rien n'est envoyé : le rapport est un ZIP qui reste sur ce PC jusqu'à ce que vous le partagiez vous-même.

| Élément | Contenu |
| --- | --- |
| **Journal du moteur** | les journaux de la dernière partie et de la précédente |
| **Dernière mesure du benchmark** | les journaux du benchmark et les résultats |
| **Journaux de plantage** | les rapports de plantage trouvés |
| **Journaux des shaders** | ce qui a été préparé, et les messages du moteur |
| **Journal du lanceur** | démarrages du lanceur, parties et profil moteur utilisé |
| **Résumé du système** | carte graphique, pilote, Windows, mémoire, vérification du PC, TrueKeys s'il est installé, paramètres de Indica et du jeu, et ce que Windows a noté sur la carte graphique, le moteur et les redémarrages brutaux du PC autour du dernier arrêt |

Depuis Aide, le journal du moteur, les journaux des shaders, le journal du lanceur et le résumé du système sont activés. Après un arrêt, et avec **Exporter…**, tout élément trouvé est activé.

1. Dites **ce qui s'est passé, et quand**. Le texte entre dans le ZIP sous le nom `problem.txt`, masqué comme le reste. N'indiquez rien de personnel.
2. Choisissez les éléments. **Aperçu en texte** montre un résumé avec la fin du journal du moteur, masqué, que vous pouvez modifier et copier à la place.
3. **Enregistrer le rapport…** écrit un seul ZIP dans le dossier choisi ; son `README.txt` liste ce qui a été laissé de côté. **Afficher dans le dossier** le montre ensuite.
4. Pour demander de l'aide, joignez vous-même le ZIP à votre message au projet Indica (lien dans Paramètres › À propos). Le partager, c'est votre choix : c'est un simple ZIP, que vous pouvez relire avant.

Les rapports qu'une version antérieure gardait pour les envoyer restent sur ce PC et ne partent jamais.

### Ce qui est masqué

Les chemins privés, les noms d'utilisateur et d'ordinateur et les jetons sont masqués, dans votre texte aussi ; d'un long journal, seuls le début et la fin sont gardés, avec une ligne qui dit combien il manque entre les deux. Les adresses e-mail deviennent `[e-mail]` ; un lien ne garde que son site ; les adresses IP et les identifiants sont masqués. Les fichiers de jeu et les sauvegardes ne sont jamais inclus.
