# Écrire un script hook

`Docs / Mods / Écrire un script hook`

Le point d'entrée qu'appelle Indica dans un script hook, ses règles, et comment tester un hook.

**Sur cette page :** [Le point d'entrée](#le-point-d-entrée) · [Quand il est appelé](#quand-il-est-appelé) · [Règles](#règles) · [Tester un hook](#tester-un-hook) · [Sans le lanceur](#sans-le-lanceur)

Un script hook est une DLL 64 bits (`.dll` ou `.asi`) que Indica charge après les mods `.dll` et appelle une fois avec le jeu, avant son premier code. Les joueurs l'ajoutent dans l'onglet **Mods** d'un jeu par **Ajouter un mod…**, comme tout mod : Indica voit le point d'entrée ci-dessous et le marque **Script hook** ; voir [Mods](mods.fr.md).

Pour transformer en script hook un mod écrit pour un autre chargeur, suivez [le skill](mcp.fr.md#le-skill) livré avec Indica, seul ou avec une IA : ce qui change, les pièges, et un exemple en C et en Rust. Il est écrit en anglais.

## Le point d'entrée

Exportez une fonction C, `coroq_on_title_mapped` :

```c
#include <stdint.h>
#include <wchar.h>

typedef struct CoroqTitleInfo {
    uint32_t struct_size;    /* 32 aujourd'hui ; ne lire que les champs connus */
    uint32_t version;        /* 1 */
    void *image_base;        /* où l'exécutable du jeu est projeté */
    uint64_t image_size;     /* sa taille en mémoire (SizeOfImage) */
    const wchar_t *exe_path; /* chemin complet de l'exécutable du jeu, UTF-16, valable toute la partie */
} CoroqTitleInfo;

__declspec(dllexport) int32_t coroq_on_title_mapped(const CoroqTitleInfo *info);
```

| Champ | Valeur |
| --- | --- |
| `struct_size` | la taille de la structure transmise, 32 ou plus |
| `version` | 1 |
| `image_base`, `image_size` | où se trouve l'exécutable du jeu en mémoire, et sa taille |
| `exe_path` | l'exécutable du jeu, en UTF-16, valable jusqu'à la fin de la partie |

## Quand il est appelé

1. Indica projette le jeu et lie ses imports.
2. Indica pose ses propres crochets.
3. Les mods `.dll` se chargent.
4. Chaque script hook se charge, dans l'ordre de la liste, et sa fonction `coroq_on_title_mapped` est appelée aussitôt, sur le fil de démarrage du moteur.
5. Les scripts `.asi` du dossier des mods se chargent : ils trouvent les bibliothèques des script hooks déjà en mémoire.
6. Les DLL du jeu démarrent, puis ses rappels TLS et son point d'entrée.

## Règles

- Rendez 0. Toute autre valeur est notée `refused: mapped-title callback returned <n>` ; la DLL reste chargée.
- Sans l'export, le hook est noté `refused: missing mapped-title callback`. Son `DllMain` a déjà tourné à ce moment-là.
- Vérifiez `version` et `struct_size` avant de lire la structure.
- Rendez la main vite. Le jeu n'a pas encore démarré : ne l'attendez pas dans l'appel, lancez votre propre fil.
- Gardez `DllMain` court : le verrou du chargeur de Windows est pris.
- Compilez en x64. Une DLL 32 bits est refusée (`os error 193`).
- Si votre hook charge lui-même des scripts `.asi`, lisez-les dans le dossier `plugins` à côté de sa DLL : quand un script du dossier des mods porte le même nom que l'un d'eux, Indica le laisse à votre hook.
- Le jeu est la version console. Des adresses prises dans une autre version ne s'appliquent pas : vérifiez la version visée, par exemple l'horodatage PE de son exécutable, et restez inerte sur toute autre.

> [!NOTE]
> Un mod ordinaire, du dossier des mods, ne reçoit aucun appel : seul son `DllMain` s'exécute, avant le premier code du jeu. Pour agir sur le jeu lui-même, écrivez un script hook.

## Tester un hook

1. Gardez le hook et ses fichiers dans un dossier à eux.
2. Dans l'onglet **Mods** du jeu, activez **Liste propre à ce jeu**, puis **Ajouter un mod…** : le hook ne se charge qu'avec ce jeu.
3. Ouvrez la Fenêtre du journal (Paramètres › Confidentialité) et lancez le jeu. Le moteur écrit une ligne par hook :

   ```
   host dll       "C:\\Mods\\mon-hook\\mon-hook.dll" loaded
   host dll       "C:\\Mods\\autre\\autre.dll" refused: missing mapped-title callback
   ```

4. Après la partie, l'onglet Mods ne dit rien quand le hook s'est chargé, et **Non chargé la dernière fois** avec la raison sinon ; les lignes du moteur sont dans `%APPDATA%\Indica\session.log`.

Écrivez le journal de votre hook à côté de sa DLL : l'onglet Mods y lit un journal de ScriptHook (`shvi.log`) pour signaler un conflit probable entre deux hooks. Pour un hook qui arrête le jeu, voir [Journaux et rapports de plantage](crash-reports.fr.md) : les rapports de plantage nomment chaque module tiers chargé dans le jeu.

## Sans le lanceur

Les scripts qui lancent eux-mêmes `native\coroq-engine.exe` passent les listes dans deux variables. Le lanceur pose ou retire les deux à chaque lancement, d'après ses propres listes.

| Variable | Valeur |
| --- | --- |
| `COROQ_LOAD_DLLS` | chemins complets des script hooks, séparés par `;`, dans l'ordre de chargement |
| `COROQ_MODS` | noms de fichiers du dossier des mods, séparés par `;`, dans l'ordre de chargement (`all` : tous ses `.dll` et `.asi`) ; les `.asi` se chargent après les script hooks |
