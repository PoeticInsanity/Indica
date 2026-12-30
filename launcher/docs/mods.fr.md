# Guide des mods de Indica

`Docs / Mods / Guide des mods`

Ajouter des mods et des script hooks à un jeu, choisir leur ordre, et comprendre pourquoi l'un d'eux ne se charge pas.

**Sur cette page :** [En bref](#en-bref) · [Pas à pas](#pas-à-pas) · [1. Installer un mod](#1-installer-un-mod) · [2. L'onglet Mods](#2-l-onglet-mods) · [3. Script hooks : `coroq_on_title_mapped`](#3-script-hooks-coroq_on_title_mapped) · [4. Journaux, et un mod qui plante](#4-journaux-et-un-mod-qui-plante) · [5. Mods connus pour poser problème](#5-mods-connus-pour-poser-problème) · [6. Compléments QoL et Homestead](#6-compléments-qol-et-homestead) · [7. Aide-mémoire pour les agents](#7-aide-mémoire-pour-les-agents)

Pour les joueurs, les auteurs de mods et leurs agents. Version anglaise : `mods.md`.

## En bref

- **Votre premier mod ?** Suivez le [pas à pas](#pas-à-pas), du téléchargement au jeu.
- **Mod** : un fichier `.dll` ou `.asi` copié dans le dossier des mods et chargé avant le jeu.
- **Script hook** : une DLL gardée dans son propre dossier, qui reçoit le jeu avant son premier code, comme un chargeur d'`.asi`.
- **Les fichiers `.asi`** sont des scripts. Ajoutez-les comme tout mod ; ils se chargent après les script hooks. Ceux faits pour ScriptHook ou un autre chargeur vont plutôt dans le dossier `plugins` de ce chargeur : l'onglet Mods le dit.
- Seuls les fichiers que vous ajoutez se chargent ; chacun a son interrupteur.
- Indica ne modifie jamais les fichiers du jeu. Ne mettez pas de DLL dans le dossier du jeu, sauf [TrueKeys](f10-controls.fr.md#truekeys), dont c'est la place.

> [!WARNING]
> Les mods et les script hooks s'exécutent avec tous les droits sur votre PC : n'utilisez que ceux d'auteurs de confiance.

## Pas à pas

Votre premier mod, du téléchargement au jeu. Chaque étape dit ce que vous devez voir. Les sections numérotées, plus bas, donnent les détails.

> [!NOTE]
> ViceHook, ScriptHook et les mods faits pour eux sont le travail d'autres personnes, et nous ne les avons pas essayés. Ce que ce guide dit d'un chargeur vient de la page de son auteur : si les deux ne disent pas la même chose, suivez la page de l'auteur.

### Étape 1 : préparer les fichiers

1. Téléchargez le mod sur la page de son auteur, puis extrayez l'archive : clic droit, **Extraire tout…**. Ne prenez pas un fichier directement dans l'archive.
2. Regardez sur cette page si le mod a besoin d'un **chargeur** : une DLL qui lance de petits mods, les fichiers `.asi`. Les plus courants sont ViceHook et ScriptHook.
3. Prenez **un seul chargeur** : deux dans la même partie se gênent.

### Étape 2 : ouvrir le dossier des mods

Ouvrez la page du jeu, puis son onglet **Mods**, et cliquez sur **Dossier** (**Ouvrir le dossier des mods** tant qu'il n'y a aucun mod). Indica ouvre ce dossier, et le crée la première fois :

`%LOCALAPPDATA%\Indica\mods`

Vos mods vont là, jamais à côté du jeu : Indica ne charge aucun mod depuis le dossier du jeu. Seul TrueKeys va dans le dossier du jeu.

### Étape 3 : installer le chargeur

Votre mod n'a pas besoin de chargeur ? Passez à l'étape 5.

1. Dans le dossier des mods, créez un dossier au nom du chargeur, par exemple `ViceHook`, et mettez-y tous les fichiers du chargeur.
2. Dans l'onglet **Mods**, cliquez sur **Ajouter un mod…** et choisissez ce fichier dans ce dossier :

| Chargeur | Ce qu'il faut télécharger | Le fichier à choisir |
| --- | --- | --- |
| ViceHook | la version 0.33.2 ou une plus récente | `ViceHook.dll` |
| ScriptHook | son archive habituelle | `shvi_core.dll` |

Vous devez voir **une seule ligne**, marquée **Script hook**, avec son interrupteur activé. Les autres DLL du chargeur n'ont pas besoin de ligne : il les ouvre lui-même.

### Étape 4 : placer les mods du chargeur

Les mods faits pour un chargeur vont à côté de lui, pas dans l'onglet **Mods** :

| Chargeur | Où vont ses mods |
| --- | --- |
| ViceHook | dans le même dossier que `ViceHook.dll` |
| ScriptHook | dans le dossier `plugins` à côté de `shvi_core.dll` |

Quand un mod vient avec un dossier ou un fichier de réglages, sa page dit où les mettre, souvent à côté de son `.asi`. L'onglet **Mods** ne montre pas ces mods, car c'est le chargeur qui les lance. Pour en désactiver un, sortez son `.asi` de ce dossier.

### Étape 5 : ajouter un mod sans chargeur

Dans l'onglet **Mods**, cliquez sur **Ajouter un mod…** et choisissez son `.dll` ou son `.asi`, ou déposez le fichier sur l'onglet. Indica le copie dans le dossier des mods et l'active. S'il vient avec d'autres fichiers, copiez-les vous-même dans le dossier des mods.

### Étape 6 : vérifier, puis jouer

1. Regardez les interrupteurs : seul ce qui est activé se charge. Un fichier que vous avez copié vous-même dans le dossier des mods reste désactivé jusqu'à ce que vous l'activiez.
2. Regardez sous le bouton **Jouer** : il dit combien de mods sont actifs. Un chargeur compte pour un, quel que soit le nombre de mods qu'il lance.
3. Jouez. Si le jeu s'arrête, fermez le message et relancez le jeu une fois : certains mods ne créent leurs fichiers qu'au premier lancement. D'après son auteur, ViceHook laisse ensuite de côté un mod qui a fait planter le jeu. Si le jeu s'arrête encore, passez à l'étape 7.

### Étape 7 : si le jeu ne démarre plus

1. Cliquez sur **Jouer une fois sans mods**, dans le message affiché quand le jeu s'arrête, ou sous la liste de l'onglet **Mods**. Vos mods restent activés pour le lancement suivant.
2. Le jeu s'arrête encore ? Les mods de cet onglet ne sont pas en cause : voyez [Dépannage](troubleshooting.fr.md). Si vous avez installé [TrueKeys](f10-controls.fr.md#truekeys), il tourne encore : pour l'écarter, mettez **Clavier et souris gérés par** sur Indica.
3. Le jeu démarre ? Un de vos mods est en cause. Désactivez le dernier ajouté, puis jouez. Toujours bloqué ? Désactivez celui d'avant, et ainsi de suite. Pour un mod de chargeur, sortez plutôt son `.asi` du dossier.
4. Dans l'onglet **Mods**, une ligne en rouge sous un mod dit pourquoi il n'a pas pu se charger.
5. Pour un chargeur ou ses mods, lisez le journal du chargeur, à côté de sa DLL : `ViceHook.log`, `vise.log` ou `shvi.log`.

| Ce que vous voyez | Ce que cela veut dire | Que faire |
| --- | --- | --- |
| La ligne du chargeur ne dit pas **Script hook** | cette version n'est pas faite pour Indica | retirez-la, puis prenez celle de l'étape 3 |
| « c'est ScriptHook qui doit le lancer » | ce mod ne fait rien sans ce chargeur | mettez-le dans le dossier `plugins` du chargeur (étape 4) |
| « il lui faut ViceHook.dll », ou un autre fichier | son chargeur n'est pas là, ou il manque un de ses fichiers | installez le chargeur (étape 3), ou mettez le fichier à côté du mod |
| « il a refusé de démarrer ; son propre journal dit pourquoi » | souvent, il est fait pour une autre version du jeu | lisez son journal, puis cherchez une version plus récente du mod |
| « Sans doute en conflit avec un autre script hook » | deux chargeurs sont activés | n'en gardez qu'un d'activé |
| Un `.asi` se lance alors que son interrupteur est désactivé | ViceHook lance tous les `.asi` à côté de lui | sortez ce `.asi` de ce dossier |
| Aucune erreur, mais rien de neuf dans le jeu | le mod attend peut-être une touche, ou n'est pas fait pour cette version du jeu | cherchez sur sa page la touche qui l'ouvre, puis lisez son journal |

### Étape 8 : tout enlever

1. Dans l'onglet **Mods**, ouvrez le menu **…** de chaque ligne, puis **Retirer…**. Un mod va dans **Mods retirés**, en bas de l'onglet, et **Remettre** l'en fait revenir. Un chargeur gardé dans son propre dossier quitte seulement la liste.
2. Cliquez sur **Dossier** et supprimez le dossier du chargeur.

Rien à réparer dans le jeu : Indica ne modifie jamais ses fichiers. Seul TrueKeys en remplace un, si vous l'avez mis dans le dossier du jeu.

### Avec une IA

Un client d'IA relié à Indica peut vérifier un mod que vous avez téléchargé, vous dire ce qui manque, et l'installer une
fois que vous avez accepté. Voir [Les mods avec une IA](mcp.fr.md#les-mods-avec-une-ia).

## 1. Installer un mod

### Dossiers

| Quoi | Où |
| --- | --- |
| Mods | `%LOCALAPPDATA%\Indica\mods` |
| Mods retirés | `%LOCALAPPDATA%\Indica\mods\removed` |
| Script hooks | là où vous les gardez : n'importe quel dossier de ce PC, par chemin absolu (pas un chemin réseau) |
| Listes et ordre | `%APPDATA%\Indica\settings` (`mods`, `scriptHooks`, `scriptHooksOff` ; par jeu : `ownMods` et les trois mêmes) |
| Journaux et rapports de plantage | `%APPDATA%\Indica` |

En [mode portable](settings.fr.md#mode-portable), ces dossiers sont dans celui de Indica, sous `portable`.

### Un mod

1. Ouvrez la page du jeu (sa vignette dans la bibliothèque, ou son nom dans la barre latérale), puis son onglet **Mods**.
2. Cliquez sur **Ajouter un mod…**, ou déposez les fichiers `.dll` et `.asi` sur l'onglet. Ils sont copiés dans le dossier des mods et activés.
3. Les mods actifs se chargent dans l'ordre affiché. Pour le changer, glissez une ligne, ou utilisez **Monter** et **Descendre** dans son menu (Alt+Haut, Alt+Bas au clavier).
4. Lancez le jeu. Quand un mod ne s'est pas chargé, sa ligne dit pourquoi après la partie.

Vous pouvez aussi copier vous-même un `.dll` ou un `.asi` dans le dossier des mods (**Dossier** l'ouvre) : l'onglet suit le dossier de lui-même, et le nouveau fichier reste désactivé jusqu'à ce que vous l'activiez.

Quand un mod vient avec d'autres fichiers (un `.ini`, par exemple), copiez-les aussi dans le dossier des mods : Indica ne prend que le `.dll` ou le `.asi`.

### Un script hook

1. Gardez le hook et ses fichiers dans un dossier à lui, par exemple `C:\Mods\mon-hook\`. Laissez-le là : Indica l'utilise sur place.
2. Cliquez sur **Ajouter un mod…** et choisissez sa `.dll` (ou son `.asi`). Indica lit le fichier, y voit `coroq_on_title_mapped` et marque la ligne **Script hook**. Les script hooks se chargent après les mods `.dll` et avant les scripts `.asi`, dans l'ordre affiché.
3. Retirer un script hook ne fait que l'ôter de la liste : ses fichiers restent où ils sont.

> [!IMPORTANT]
> Un script hook doit exporter `coroq_on_title_mapped` ([section 3](#3-script-hooks-coroq_on_title_mapped)). Une DLL sans cette fonction est ajoutée comme mod.

### Les scripts `.asi`

Un fichier `.asi` est une DLL sous un autre nom. Ajoutez-le comme tout mod : il est copié dans le dossier des mods, avec le même interrupteur et le même menu. Les scripts `.asi` se chargent après les script hooks : un script écrit pour un chargeur trouve donc ce chargeur déjà là. Ajoutez aussi le chargeur.

Certains scripts ne font rien tant que leur chargeur ne les lance pas. L'onglet ne les ajoute pas, et nomme le chargeur :

| Fait pour | Où mettre le script |
| --- | --- |
| ScriptHook | le dossier `plugins\` à côté de sa `shvi_core.dll` |

Les scripts faits pour ViceHook vont à côté de `ViceHook.dll` : il lance tous les `.asi` de son propre dossier. Ne les ajoutez pas en plus dans l'onglet.

Pour en utiliser un avec ScriptHook :

1. Ajoutez le chargeur (son cœur, `shvi_core.dll`) : c'est un script hook.
2. Mettez les `.asi` dans son dossier `plugins\`.
3. Le chargeur écrit son propre journal à côté de lui (`shvi.log`).

Un script ne se charge jamais deux fois. Quand un fichier du même nom est déjà dans le jeu, ou dans le dossier `plugins\` d'un script hook chargé, celui du dossier des mods est laissé de côté et le journal le dit.

Les chargeurs qui se font passer pour une DLL de Windows dans le dossier du jeu (`dinput8.dll`, `version.dll`, `winmm.dll`…) ne servent pas : Indica charge le jeu lui-même. Utilisez un script hook.

### Ordre de chargement

1. Indica pose ses propres crochets sur le jeu.
2. Les mods `.dll` se chargent, dans l'ordre de la liste.
3. Les script hooks se chargent, dans l'ordre de la liste ; la fonction `coroq_on_title_mapped` de chacun est appelée dès qu'il est chargé.
4. Les scripts `.asi` se chargent, dans l'ordre de la liste.
5. Les DLL du jeu démarrent, puis son premier code s'exécute.

> [!NOTE]
> Un mod ou un script hook qui échoue est noté dans le journal et laissé de côté ; le jeu démarre quand même.

### Tous les jeux, ou un seul

- **La liste commune** sert à tout jeu qui n'a pas sa propre liste. L'onglet **Mods** d'un jeu la montre tant que **Liste propre à ce jeu** est désactivé, et ce que vous y changez vaut pour tous les jeux qui la suivent.
- Activez **Liste propre à ce jeu** dans l'onglet **Mods** d'un jeu : ce jeu ne charge que sa propre liste ; la liste commune ne s'applique plus à lui. Sa liste part d'une copie de la liste commune. Désactivez-le pour revenir à la liste commune.
- Les changements valent au lancement suivant. Les listes ne se modifient pas pendant une partie.

### Pendant un benchmark

Le benchmark désactive vos mods et script hooks et ne charge que son propre hook ; vos listes reviennent à la partie suivante. Un benchmark ne mesure donc jamais un mod. Pour voir ce que coûte un mod, jouez au même endroit avec et sans lui, avec le panneau de performances (F9).

## 2. L'onglet Mods

L'onglet **Mods** de la page d'un jeu est celui de ce jeu :

- **Ajouter un mod…** et **Dossier**, en tête de la liste. On peut aussi déposer des fichiers `.dll` et `.asi` sur l'onglet.
- **La liste** : chaque ligne donne le nom (la description de la DLL, sinon son nom de fichier), le fichier, sa version et sa taille, le menu et l'interrupteur. **Script hook** marque les DLL qui reçoivent le jeu. Les mods actifs viennent d'abord, dans leur ordre de chargement. Un mod activé mais absent du dossier le dit.
- **Le menu d'une ligne** : **Monter**, **Descendre**, son dossier, **Retirer…**.
- **Sous une ligne**, après une partie, quand quelque chose n'a pas marché, d'après `session.log` :
  - **Non chargé la dernière fois**, avec la raison en mots simples, et le nom du fichier dont il a besoin quand il en manque un ; la ligne du moteur s'affiche en la survolant ([section 4](#4-journaux-et-un-mod-qui-plante)).
  - **Sans doute en conflit avec un autre script hook** : au moins deux script hooks étaient chargés, et le `shvi.log` à côté de celui-ci, écrit pendant cette partie, dit qu'il n'a pas pris la main sur le jeu.
- **Liste propre à ce jeu** : désactivé, l'onglet montre et change la liste commune ; activé, il ne change que la liste de ce jeu.
- **Jouer une fois sans mods** : lance ce jeu maintenant sans ses mods ni ses script hooks ; ils restent activés pour la suivante.
- **Mods retirés**, en bas, quand il y en a : les mods retirés vont dans `mods\removed` et ne sont jamais effacés sans question. **Remettre** en rend un ; **Supprimer…** redemande avant de l'effacer. Ajouter un fichier dont le nom existe déjà pose d'abord une question, et l'ancien fichier rejoint les retirés.
- **TrueKeys** : si ce mod clavier et souris est dans le dossier du jeu, sa version, un lien vers sa page, et qui gère le clavier et la souris, TrueKeys ou Indica. Indica ne l'installe pas.
- **Guide des mods** : ce fichier.

## 3. Script hooks : `coroq_on_title_mapped`

Indica appelle une fonction de chaque script hook, une fois :

```c
#include <stdint.h>
#include <wchar.h>

typedef struct CoroqTitleInfo {
    uint32_t struct_size;    /* 32 aujourd'hui ; ne lire que ce que l'on connaît */
    uint32_t version;        /* 1 */
    void *image_base;        /* où l'exécutable du jeu est projeté */
    uint64_t image_size;     /* sa taille en mémoire (SizeOfImage) */
    const wchar_t *exe_path; /* chemin absolu de l'exécutable du jeu, UTF-16, valable toute la partie */
} CoroqTitleInfo;

__declspec(dllexport) int32_t coroq_on_title_mapped(const CoroqTitleInfo *info);
```

- Quand : sur le fil de démarrage du moteur, une fois le jeu projeté et ses imports liés, après les crochets de Indica et les mods `.dll`, avant les scripts `.asi`, le démarrage des DLL du jeu, ses rappels TLS et son point d'entrée.
- Rendez 0. Toute autre valeur est notée `refused: mapped-title callback returned <n>` ; la DLL reste chargée.
- Sans l'export, le hook est noté `refused: missing mapped-title callback`. Son `DllMain` a déjà tourné à ce moment-là.
- Vérifiez `version` (1) et `struct_size` (32 ou plus) avant de lire.
- Rendez la main vite. N'attendez pas le jeu dans l'appel : il n'a pas encore démarré. Lancez votre propre fil pour l'attendre.
- Gardez `DllMain` court (le verrou du chargeur de Windows est pris).
- Compilez en x64. Une DLL 32 bits est refusée (`os error 193`).
- Le jeu est la version console. Des adresses prises dans une autre version ne s'appliquent pas : vérifiez la version que vous visez (par exemple l'horodatage PE de son exécutable) et restez inerte sur toute autre.

> [!NOTE]
> Un mod (un fichier du dossier des mods) ne reçoit aucun appel de Indica : seul son `DllMain` s'exécute, avant le premier code du jeu. Pour agir sur le jeu, écrivez un script hook.

Pour les scripts et les agents qui lancent eux-mêmes `native\coroq-engine.exe`, le lanceur passe les listes dans deux variables (il les pose ou les retire à chaque lancement, d'après ses listes) :

| Variable | Valeur |
| --- | --- |
| `COROQ_MODS` | noms de fichiers du dossier des mods séparés par `;`, dans l'ordre de chargement (`all` : tous ses `.dll` et `.asi`, par nom) ; les `.asi` se chargent après les script hooks |
| `COROQ_LOAD_DLLS` | chemins absolus des script hooks séparés par `;`, dans l'ordre de chargement |

En mode portable, il donne aussi le dossier des mods : `COROQ_MODS_DIR`, un chemin absolu. Sans cette variable, le moteur lit `%LOCALAPPDATA%\Indica\mods`.

`coroq-cli launch` prend les listes du lanceur, comme le bouton Jouer.

## 4. Journaux, et un mod qui plante

### Où regarder

| Quoi | Où |
| --- | --- |
| Le journal du moteur de la dernière partie | `%APPDATA%\Indica\session.log` (la partie d'avant : `session-previous.log`). Gardé tant que Paramètres › Confidentialité › **Journal de la partie** est activé (par défaut). |
| En direct, pendant une partie | Paramètres › Confidentialité › **Fenêtre du journal** : les mods et script hooks font partie des lignes affichées par défaut. |
| Rapports de plantage | `%APPDATA%\Indica\crash-<date>-<heure>.txt`, avec un `.dmp` à côté (les 20 plus récents sont gardés). |
| Le journal propre d'un ScriptHook | `shvi.log`, à côté de sa `.dll` |
| Le journal du lanceur | `%APPDATA%\Indica\launcher.log` |

### Les lignes de `session.log`

Une ligne par mod et par script hook, chargé ou refusé (le moteur écrit les chemins avec des barres obliques inverses doublées) :

```
mod            "C:\\…\\Indica\\mods\\free-camera.dll" loaded
mod            "loose-files.dll" refused: file missing from mods folder
host dll       "C:\\Mods\\mon-hook\\shvi_core.dll" loaded
host dll       "C:\\Outils\\trainer.dll" refused: missing mapped-title callback
mod            "C:\\…\\Indica\\mods\\aerien.asi" refused: Le module spécifié est introuvable. (os error 126); missing: Loader.dll
mod            "C:\\…\\Indica\\mods\\marche.asi" left to its loader, which has "C:\\Mods\\mon-hook\\plugins\\marche.asi"
```

| Raison | Sens | Que faire |
| --- | --- | --- |
| `file missing from mods folder` | le mod est activé, mais son fichier a quitté le dossier | le remettre, ou le désactiver |
| `expected a .dll or .asi file name` | pas un nom de mod | seuls les fichiers `.dll` et `.asi` sont des mods |
| `missing mapped-title callback` | une DLL sans `coroq_on_title_mapped`, donnée comme script hook | l'ajouter comme mod, ou demander à son auteur un script hook pour Indica |
| `mapped-title callback returned <n>` | le script hook a refusé le jeu (souvent : une autre version du jeu) | lire le journal propre du hook |
| `… (os error 126)` | la DLL, ou une DLL dont elle a besoin, est introuvable (un runtime manquant, un fichier qui devrait être à côté) | installer ce qu'il lui faut ; garder les fichiers d'un hook à côté de lui |
| `… (os error 126); missing: <fichiers>` | les fichiers dont il a besoin et qui ne sont pas sur ce PC | pour un `.asi`, ajouter le chargeur pour lequel il est fait ; sinon les mettre à côté de lui, ou installer le logiciel qui les fournit |
| `loaded already, from <chemin>` | un fichier du même nom était déjà dans le jeu, souvent lancé par un chargeur | rien, ou n'en garder qu'un des deux |
| `left to its loader, which has <chemin>` | le dossier `plugins\` d'un script hook contient un fichier du même nom | rien, ou n'en garder qu'un des deux |
| `… (os error 193)` | pas une DLL x64 | prendre sa version 64 bits |
| `… (os error 1114)` | son `DllMain` a échoué | demander à son auteur |

> [!NOTE]
> Le texte avant `(os error <n>)` est le message de Windows, dans la langue de Windows : fiez-vous au numéro.

### Quand le jeu s'arrête

1. **« Le jeu s'est arrêté de façon inattendue »** : ce qui s'est passé, ce qu'il faut faire, et **Jouer une fois sans mods** quand des mods étaient chargés. « Le jeu s'est figé, puis s'est arrêté de lui-même » signifie que le jeu ne répondait plus et que son propre chien de garde l'a arrêté. Un mod ou un script qui attend le jeu est un suspect habituel.
2. **Le rapport de plantage** (`crash-<date>-<heure>.txt`). Ses premières lignes :

   ```
   cause: crash|device-removed|hang|out-of-memory|unsupported|other
   code: 0x…
   engine: coroq <version> <commit>
   console: series-x|series-s
   time: <UTC>
   summary: <une phrase>[ Third-party modules in the game: <noms>.]
   ```

   Le détail liste `third-party modules (<n>, a fault may be theirs): …` : chaque module qui n'est ni de Windows, ni du pilote graphique, ni de Indica, ni du jeu. Vos mods, vos script hooks et leurs `.asi` y figurent, comme les injecteurs et les overlays lancés à part (marqués `(overlay)`). `(mapped as the title's, not in the game's package)` désigne une DLL ajoutée au dossier du jeu, ou une DLL du jeu remplacée. Un cadre de votre DLL dans la trace d'appels est un signe fort.
3. **Isolez.** Désactivez tous les mods et script hooks (ou donnez au jeu une liste propre vide), rejouez au même endroit, puis réactivez-les par moitié.
4. **Hooks de type ScriptHook** : lisez leur `shvi.log`. `required signatures missing for title build …; staying inert` : fait pour une autre version du jeu. `tick hook failed; staying inert` : un autre hook a pris la main sur le jeu avant lui.
5. **Signalez-le.** **Aide** › **Signaler un problème** enregistre sur ce PC un ZIP des journaux et des rapports de plantage. Dites quels mods étaient activés, et leurs versions. Si cela n'arrive qu'avec un mod, prévenez d'abord son auteur.

Codes de sortie du moteur : 0 normal, 1 erreur de démarrage, 2 PC ou Windows refusé, 3 plantage, 4 carte graphique perdue, 5 blocage, 6 mémoire épuisée.

## 5. Mods connus pour poser problème

- **Deux script hooks de type ScriptHook dans la même partie.** Seul le premier prend la main sur le jeu. Le `shvi.log` du second dit `0 raw hits`, `tick needs the script_call detour…` et `tick hook failed; staying inert`, et l'onglet Mods le dit **sans doute en conflit** avec l'autre. Gardez-en un seul.
- **Trainers, injecteurs et overlays lancés à part**, hors de l'onglet Mods. Ils entrent dans le jeu sans que Indica le sache, restent pendant un benchmark (fermez-les avant) et apparaissent dans les rapports de plantage comme modules tiers. Le module de capture de NVIDIA (`nvspcap64.dll`) figure dans beaucoup de rapports : l'application NVIDIA le charge même overlay coupé, et il n'est pas une cause à lui seul.
- **ReShade et ses add-ons** (`.addon`, `.addon64`). L'onglet Mods ne charge pas ReShade, et ReShade dans le processus du moteur (DLSS, génération d'images, menu F10) n'est ni testé ni pris en charge.
- **Le correctif météo de sov87.** Il corrige la logique du jeu lui-même (météo, saisons) : c'est un mod de jeu, pas un défaut de Indica, car le jeu se comporte de la même façon sur console, et Indica ne l'intègre pas. Il demande ReShade, que l'onglet Mods ne charge pas : les add-ons ReShade ne sont pas pris en charge, alors qu'une DLL de mod ou un script hook se charge avant le premier code du jeu.
- **Les mods faits pour une autre version du jeu** (une autre plateforme ou une autre version) : leurs adresses ne correspondent pas. Un mod soigné reste inerte et le dit dans son journal ; les autres plantent.
- **Des DLL dans le dossier du jeu** : les chargeurs par substitution (`dinput8.dll`, `version.dll`…) ne servent pas, et une DLL ajoutée là ou qui remplace une DLL du jeu est nommée dans les rapports de plantage. Gardez le dossier du jeu tel qu'il a été installé. [TrueKeys](f10-controls.fr.md#truekeys) fait exception : il remplace le chargeur FidelityFX du jeu et Indica le connaît.
- **Les DLL 32 bits** : refusées (`os error 193`).

## 6. Compléments QoL et Homestead

Les compléments QoL sont gérés par Indica séparément de vos mods. Sur la page d’un jeu, ouvrez **Paramètres** › **Système** : la section **Améliorations QoL** contient une ligne par complément. Leurs fichiers n’apparaissent jamais dans l’onglet **Mods**.

| Ligne | Effet |
| --- | --- |
| **Fair Races** | Limite les coureurs IA à votre vitesse maximale ; **Scroll Lock** ouvre son panneau. |
| **Kerosene** | Plugin ViceHook avec menu, caméra et réglages visuels ; **F4** l’ouvre. |
| **Radio Spotify** | Radio Spotify optionnelle dans le jeu ; nécessite votre propre configuration Spotify. |
| **Présence Discord** | Affiche **Playing Grand Theft Auto VI** dans Discord pendant que vous jouez, avec la durée de session uniquement, via l’application officielle du jeu. Désactivée, aucune connexion à Discord n’est faite. |
| **Leonida Motels** | Chambres à louer dans quatre motels avec la scène de sommeil du jeu, le vestiaire et les icônes de carte ; téléchargé à l’activation, désactivé par défaut. |
| **Homestead** | Achetez, meublez et vendez des maisons et des garages en jeu libre ; **H** l’ouvre à pied ; téléchargé à l’activation, désactivé par défaut. |

Chaque ligne a son propre interrupteur. Désactivez une ligne et ce complément n’est pas chargé. Les changements s’appliquent au prochain lancement. **Leonida Motels** et **Homestead** ne sont pas fournis avec Indica : en activer un demande d’abord confirmation, puis le télécharge depuis sa version officielle. Ils ne sont jamais activés automatiquement.

**Indica ne crée ni ne modifie jamais les réglages de Homestead.** Mettez vous-même **Settings › General › Controller shortcut › Off** pour éviter un conflit L3 + R3 (LS + RS) avec l’accord Verr. Maj LS + RS de Indica. Conservez votre propre sauvegarde des sauvegardes Homestead ; Indica ne les modifie ni ne les supprime jamais. Les grandes collections de véhicules Homestead ou leur vente sont des risques pour vos données ; Indica ne les change pas.

## 7. Aide-mémoire pour les agents

- Dossier des mods : `%LOCALAPPDATA%\Indica\mods` ; retirés : `mods\removed` ; paramètres : `%APPDATA%\Indica\settings` (JSON : `mods` = noms de fichiers, `scriptHooks` = chemins absolus, 16 au plus, `scriptHooksOff` = ceux gardés mais désactivés ; `library[].ownMods`, `library[].mods`, `library[].scriptHooks`, `library[].scriptHooksOff`).
- Variables du moteur : `COROQ_MODS` (noms de fichiers `.dll` et `.asi` séparés par `;`, ou `all`), `COROQ_LOAD_DLLS` (chemins absolus séparés par `;`). Le lanceur pose ou retire les deux à chaque lancement, d'après la liste du jeu ou la liste commune ; un benchmark retire `COROQ_MODS` et ne met que son propre hook dans `COROQ_LOAD_DLLS`.

- Export d'un script hook : `int32_t coroq_on_title_mapped(const CoroqTitleInfo *)`, ABI C, x64, rend 0 ; structure `{u32 struct_size = 32; u32 version = 1; void *image_base; u64 image_size; const wchar_t *exe_path}`.
- Ordre : crochets de Indica → les `.dll` de `COROQ_MODS` dans l'ordre → `COROQ_LOAD_DLLS` dans l'ordre (chargement, puis appel) → les `.asi` de `COROQ_MODS` dans l'ordre → DLL du jeu, rappels TLS, point d'entrée.
- Lignes du journal (`%APPDATA%\Indica\session.log`) : `^\s*(mod|host dll)\s+"(.+?)"\s+(loaded|loaded already, from "<chemin>"|left to its loader, which has "<chemin>"|refused: <raison>)$` ; aussi `mods           no DLLs found` (avec `all`).
- Rapport de plantage : `%APPDATA%\Indica\crash-AAAAMMJJ-HHMMSS.txt` (+ `.dmp`) ; clés d'en-tête `cause`, `code`, `engine`, `console`, `time`, `summary` ; ligne de détail `third-party modules (<n>, a fault may be theirs): <noms>` ou `third-party modules: none`.
- Codes de sortie : 0 normal, 1 démarrage, 2 PC refusé, 3 plantage, 4 carte perdue, 5 blocage, 6 mémoire épuisée.
