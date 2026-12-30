# coroq-cli : le lanceur pour les scripts et les agents

`Docs / Ligne de commande / coroq-cli`

`coroq-cli.exe`, à côté de `Indica.exe` dans le paquet, exécute le travail du lanceur sans sa fenêtre : la même
bibliothèque, les mêmes shaders, les mêmes jeux et le même benchmark, avec une sortie en texte ou en JSON et un code de sortie
sur lequel un script peut compter.

English: [cli.md](cli.md)

**Sur cette page :** [Utilisation](#utilisation) · [Commandes et options](#commandes-et-options) · [Sortie : texte, JSON, tableau, CSV](#sortie-texte-json-tableau-csv) · [Pendant qu’un jeu tourne](#pendant-qu-un-jeu-tourne) · [Ce PC, plantages et journaux](#ce-pc-plantages-et-journaux) · [Changements : paramètres, sauvegardes, mods, shaders, touches](#changements-paramètres-sauvegardes-mods-shaders-touches) · [Mods : vérifier, ajouter, état](#mods-vérifier-ajouter-état) · [Notes de version hors ligne](#notes-de-version-hors-ligne) · [Codes de sortie](#codes-de-sortie) · [Erreurs et raisons](#erreurs-et-raisons) · [Ce qu’il affiche : JSON (`--json`)](#ce-qu-il-affiche-json-json) · [Les paramètres que connaît la ligne de commande](#les-paramètres-que-connaît-la-ligne-de-commande) · [Balayage : quels paramètres changent les performances](#balayage-quels-paramètres-changent-les-performances) · [Matrice : plusieurs paramètres dans une tâche](#matrice-plusieurs-paramètres-dans-une-tâche) · [Résultats](#résultats) · [Captures](#captures) · [Agents IA](#agents-ia) · [Fichiers](#fichiers) · [Exemples](#exemples) · [Voir aussi](#voir-aussi)

## Utilisation

```text
coroq-cli <command> [arguments] [options] [--json]
```

Par exemple, la bibliothèque, puis l’aide d’une commande en français :

```powershell
coroq-cli list --json
coroq-cli help bench --lang fr
coroq-cli doctor --format table
```

Pour les outils offerts aux agents IA par le serveur MCP local (`coroq-cli mcp`), voir [mcp.fr.md](mcp.fr.md).

- **Un seul moteur sur la carte à la fois.** Une commande qui démarre un moteur (`prepare`, `warmup`, `launch`, `bench`,
  `settings apply`) est refusée (code 4) tant qu’un moteur tourne ou que la fenêtre du lanceur est occupée par un jeu, ses
  shaders ou un benchmark. Une fenêtre au repos s’efface devant la tâche d’un agent IA, comme pour Steam, et se rouvre à
  la fin.
- **Les lectures n’ont pas besoin de verrou.** `list`, `config`, `status`, `schema`, `changelog`, `version`, `settings` (catalogue, `get`, `validate`),
  `profile`, `results`, `sessions`, `shots`, `live`, `recommend`, `vram`, `doctor`, `crash`, `logs`, `saves list`, `mods list`,
  `mods check`, `mods status`, `mods add --dry-run`, `shaders status`, `controls export` et `stop` répondent pendant que la fenêtre est ouverte ou qu’un jeu tourne, et ne
  démarrent jamais de moteur. Le `list` d’un agent donne le titre et le numéro de chaque jeu, jamais le chemin de son
  exécutable.
- **Les changements demandent d’abord.** `settings set`, `settings reset`, `recommend --apply`, `saves snapshot`, `saves restore`, `mods add`, `mods enable`,
  `mods disable`, `shaders clear`, `controls import` et `stop-game` demandent avant de changer quoi que ce soit, quel que
  soit celui qui les lance (un script comme un agent IA), et font d’abord une sauvegarde. Tapée dans une fenêtre de
  terminal, la commande y pose sa question : `y` autorise, toute autre réponse refuse. Depuis un script, ou pour un
  agent, Indica demande dans son dialogue de consentement, sur l’écran du PC.
- Rien d’autre ne démarre : ni mise à jour, ni avis, ni visite guidée, ni envoi, ni shaders en arrière-plan.
- **Une console ou un tube.** Le texte et le JSON vont à la console où tourne `coroq-cli`, ou au fichier ou au tube où il
  écrit ; Ctrl+C dans la console arrête la commande.
- `coroq-cli help <command>` (ou `coroq-cli <command> --help`) affiche l’aide de cette commande ; `coroq-cli help`, l’aide entière ;
  `--lang en|fr`, sa langue.

## Commandes et options

| Commande | Ce qu’elle fait |
| --- | --- |
| `coroq-cli list [--json]` | La bibliothèque : numéro, titre, console, état des shaders. |
| `coroq-cli prepare <game> [--level essential\|complete] [--console C] [--json]` | Prépare les shaders du jeu. |
| `coroq-cli warmup <game> [--console C] [--json]` | Prépare tous les shaders du jeu, comme le lanceur : sur une installation neuve, la passe cachée les lit d’abord, puis vient l’Essentiel, puis le reste. |
| `coroq-cli launch <game> [--profile P] [--console C] [--json]` | Lance le jeu et attend sa fin. |
| `coroq-cli bench <game> [--zones 1,2\|all] [--warm] [--profile P] [--console C] [--json]` | Le benchmark intégré : toutes les zones, ou celles données ; `--warm` les survole d’abord une fois, sans mesure. |
| `coroq-cli bench <game> --sweep <setting> [--values a,b] [--zones 1,2\|all] [--reference-runs 1-5] [--profile P] [--console C] [--json]` | Un passage court pour chaque valeur d’un paramètre, comparé à la référence (voir [Balayage](#balayage-quels-paramètres-changent-les-performances)). |
| `coroq-cli bench <game> [--set k=v]... [--matrix M \| --matrix-file -] [options] [--json]` | Une matrice de paramètres (voir [Matrice](#matrice-plusieurs-paramètres-dans-une-tâche)) ; `--matrix-file -` la lit sur l’entrée standard. |
| `coroq-cli settings [--scope graphics\|title\|engine\|all] [--json]` | Le catalogue des paramètres : clés, valeurs, défaut, moment où chacun s’applique, variable qui le remplace, contraintes (voir [Les paramètres que connaît la ligne de commande](#les-paramètres-que-connaît-la-ligne-de-commande)). |
| `coroq-cli settings get <game> [--json]` | Les valeurs en vigueur du jeu, les valeurs que son fichier contient et que le moteur refuse, les paramètres qu’une variable impose. |
| `coroq-cli settings validate - [--json]` | Des paramètres lus sur l’entrée standard, vérifiés clé par clé : un préréglage, les champs de graphics.json, ou les clés et valeurs du catalogue (et leurs contraintes). |
| `coroq-cli settings apply <game> --profile P [--json]` | Écrit le profil dans les paramètres propres du jeu, après une sauvegarde dans `agent\backups\`. Le joueur l’autorise d’abord dans le dialogue de Indica. |
| `coroq-cli settings restore <game> [--backup ID] [--json]` | Remet une sauvegarde en place (la dernière par défaut). Le joueur l’autorise d’abord. |
| `coroq-cli config [--json]` | Ce PC : cartes (VRAM, budget, pilote et sa date, Resizable BAR, GPU upload heaps, DXR, mesh shaders, SM 6.6), processeur (cœurs, fils, 3D V-Cache), mémoire et fichier d’échange, Windows, écrans, planification matérielle, mode de gestion de l’alimentation, mode d’alimentation, batterie ; ce que le moteur a vu de chaque jeu (`capabilities.json`, filtré). |
| `coroq-cli status [<game>] [--wait-prep [--timeout S]] [--json]` | Ce qui tourne (un moteur, la fenêtre et son état, la tâche d’un agent), les shaders de chaque jeu (`ready`, `partial`, `building`, `needed`), `complete_left`, `prep_incomplete`, les écrans d’accueil passés. `--wait-prep` attend tant que les shaders du jeu sont en préparation. |
| `coroq-cli schema [--json]` | Les clés de chaque ligne JSON, les codes de sortie et leurs familles, les codes d’erreur, les valeurs de `reason_id`, les paramètres et leurs contraintes. |
| `coroq-cli explain [<code>] [--json]` | Ce que signifie un code d’erreur et comment le réparer ; sans code, tous les codes avec leur numéro de sortie (voir [Erreurs et raisons](#erreurs-et-raisons)). |
| `coroq-cli changelog [version] [--lang CODE] [--json]` | Lit les notes d’une version, livrées avec le lanceur ou gardées d’une recherche de mise à jour. |
| `coroq-cli profile list \| show <name> \| save <name> (--from - \| --set k=v...) \| delete <name>` | Les profils des agents, dans `agent\profiles\`, à part des préréglages du joueur. `list` nomme aussi les fichiers de ce dossier qui ne peuvent pas servir, avec la raison (`unusable`). Remplacer un profil et supprimer demandent d’abord ; un nouveau profil ne demande que si un agent l’enregistre. |
| `coroq-cli results list [--limit N] \| show <id> [--detail full] \| compare <a> <b> \| frames <id> [--zone Z] [--step-ms 100] [--offset N --limit N]` | Les résultats des benchmarks (voir [Résultats](#résultats)). |
| `coroq-cli sessions list [--limit N] \| show <id>` | Les parties mesurées (« Mesurer cette partie »). |
| `coroq-cli shots list <id> \| get <id> <name> [--max-width 1280] [--crop x,y,w,h] \| pair <a> <b>` | Les captures d’un passage (voir [Captures](#captures)). |
| `coroq-cli stop [--json]` | Arrête la tâche de l’agent IA en cours : elle se termine par le code 5. |
| `coroq-cli results csv <id> [--offset N] [--limit M] [--json]` | Une page du `frames.csv` du passage (1000 lignes au plus), et l’endroit où la suivante commence. |
| `coroq-cli live [--watch [--count N] [--interval S]] [--json]` | Pendant qu’un jeu tourne : FPS affichés et rendus, temps par image, 1 % low, ce qui limite, VRAM utilisée et budget, compilation des shaders, upscaler (voir [Pendant qu’un jeu tourne](#pendant-qu-un-jeu-tourne)). |
| `coroq-cli stop-game [--json]` | Arrête le jeu en cours, comme Échap puis Quitter. Le joueur l’autorise d’abord. |
| `coroq-cli recommend <game> [--apply] [--json]` | Les paramètres conseillés pour ce PC, chaque changement avec sa raison ; `--apply` les écrit après une sauvegarde, le joueur l’autorisant d’abord. |
| `coroq-cli settings set <game> key=value... [--json]` | Change quelques paramètres du jeu par les clés du catalogue, après une sauvegarde dans `agent\backups\` ; `key=default` en remet un à son défaut. Le joueur l’autorise d’abord. |
| `coroq-cli settings reset <game> [--json]` | Remet les paramètres du jeu au conseil pour ce PC (tous les autres à leur défaut), après une sauvegarde. Le joueur l’autorise d’abord. |
| `coroq-cli vram <game> [--set k=v]... [--json]` | La mémoire vidéo que demandent les paramètres du jeu sur cette carte (le modèle d’ajustement de Indica), avec les valeurs `--set` essayées sur une copie. |
| `coroq-cli doctor [--json]` | Les vérifications de ce PC et comment corriger chacune (voir [Ce PC, plantages et journaux](#ce-pc-plantages-et-journaux)). |
| `coroq-cli crash list [--limit N] \| show <id> [--json]` | Les rapports de plantage du moteur : cause, module fautif, résumé ; `show` ajoute le rapport lui-même, masqué. |
| `coroq-cli logs [--launcher\|--engine] [--tail N] [--json]` | La fin de `launcher.log` (par défaut) ou de `engine.log`, 200 lignes par défaut (5000 au plus), masquée. |
| `coroq-cli saves list <game> \| snapshot <game> \| restore <game> <id> [--json]` | Les instantanés des sauvegardes ; `snapshot` en prend un, `restore` en remet un après avoir gardé les sauvegardes actuelles dans un instantané. Les deux demandent d’abord au joueur. |
| `coroq-cli mods list \| status \| enable <name> \| disable <name> [--json]` | Les mods et les script hooks, et si chacun est activé ; `status` dit ce que la dernière partie a fait de chacun. Un changement s’applique au prochain démarrage et demande d’abord au joueur. |
| `coroq-cli mods check <path> \| add <path> [--dry-run] [--replace] [--json]` | `check` lit un mod qui est sur ce PC, un `.dll`, un `.asi` ou un dossier, sans le lancer ; `add` le met à sa place, le joueur l’autorisant d’abord ; `--dry-run` dit seulement ce que ferait `add` (voir [Mods : vérifier, ajouter, état](#mods-vérifier-ajouter-état)). |
| `coroq-cli shaders status [<game>] \| clear <game> [--json]` | Les shaders de chaque jeu et la taille du cache ; `clear` vide le cache de la console du jeu (le prochain démarrage prépare de nouveau), le joueur l’autorisant d’abord. |
| `coroq-cli controls export \| import - [--json]` | Les touches (les sections partagées de `overlay.toml`) en JSON ; `import -` lit `{"bindings": {...}}` sur l’entrée standard et l’écrit dans chaque fichier de touches, après une sauvegarde. |
| `coroq-cli version [--json]` | La version du lanceur, son canal et le build du moteur. |
| `coroq-cli open data\|logs\|captures\|saves\|shaders` | Ouvre ce dossier dans l’Explorateur. Pour le joueur seulement : refusé à un agent (`not_for_agents`). |
| `coroq-cli help [<command>]` | L’aide d’une commande, ou l’aide entière. |
| `coroq-cli completion powershell\|bash\|zsh` | Un script de complétion par tabulation pour le shell (voir [Sortie](#sortie-texte-json-tableau-csv)). |

- `<game>` : son numéro dans `list`, son titre, ou le chemin de son exécutable.
- `<id>` : `run:<folder>`, `sweep:<folder>`, `sweep:<folder>/step-<n>`, `run:<folder>/run-<k>` (un passage d’une série),
  comme les donne `results list` ; une capture est `shot:<folder>/<name>`, une tâche `job:<date>-<time>-<hex>`, un rapport
  de plantage `crash:<name>` (`crash list`), un instantané des sauvegardes `save:<name>` (`saves list`).
- `C` : `series-x` ou `series-s` (par défaut : la console propre du jeu).
- `P` (`--profile`) : un préréglage enregistré dans le lanceur (son nom) ou un profil d’agent (son nom), jamais un
  fichier : un préréglage exporté entre par les Profils de Indica, ou comme profil d’agent (`profile save NAME --from - < file.json`).
  Pour `launch` et `bench`, il s’applique à une copie des paramètres du jeu pour cette seule commande ; seul `settings apply`
  change ceux du jeu.
- `--color auto|always|never` : la couleur dans les erreurs. `auto` ne colore que dans un terminal ; `NO_COLOR` l’emporte.
- Seules `mods check` et `mods add` lisent un fichier nommé sur leur ligne de commande : un mod qui est sur ce PC, par son
  chemin complet. Des paramètres, un profil ou une matrice arrivent sur l’entrée standard (`--from -`,
  `settings validate -`, `--matrix-file -`), 64 Ko au plus.
- Pour arrêter un jeu ou un benchmark, quittez le jeu (Échap pendant un benchmark), ou lancez `coroq-cli stop` pour la tâche d’un agent :
  la commande se termine par le code 5.

> [!IMPORTANT]
> Le benchmark demande que le jeu soit préparé (`prepare` ou `warmup`) et lancé une fois, écrans d’accueil passés.

## Sortie : texte, JSON, tableau, CSV

- Du texte par défaut ; `--json` (ou `--format json`) donne un objet JSON par ligne (voir [Ce qu’il affiche](#ce-qu-il-affiche-json-json)).
- `--format table` affiche les éléments d’une lecture en colonnes alignées (une colonne par clé, les longues cellules
  coupées à 48 caractères), puis sa ligne de résultat ; `--format csv` les affiche en CSV (une ligne d’en-tête, puis une
  ligne par élément, les cellules entre guillemets si elles contiennent une virgule ou un guillemet) et rien d’autre.
  Les deux ne valent que pour les lectures : `list`, `results list`, `sessions list`,
  `profile list`, `settings`, `doctor`, `recommend`, `crash list`, `saves list`, `mods list`, `mods check`, `mods status`, `shaders status` ; une tâche
  ou un changement les refuse (code 2).
- `--quiet` (`-q`) retire les lignes de progression, de démarrage et d’avertissement : en texte, seuls le résultat et
  les erreurs restent ; en JSON, seules les lignes `progress` disparaissent.
- `coroq-cli completion powershell|bash|zsh` affiche un script de complétion par tabulation : les commandes, leurs
  sous-commandes et options, les clients de `coroq-cli mcp`.

  ```powershell
  coroq-cli completion powershell | Out-String | Invoke-Expression
  ```

## Pendant qu’un jeu tourne

`coroq-cli live` lit les chiffres que calcule le panneau F9 du moteur, depuis un fichier que le moteur écrit environ une fois
par seconde tant que le lanceur le fait tourner (`%APPDATA%\Indica\live\live.json` ; rien n’écoute sur le réseau). Il
ne répond que pendant que ce jeu tourne : sinon, code 3, `game_not_running`.

Ligne `live` : `running`, `game`, `fps`, `displayed_fps` (images affichées, génération d’images comprise),
`rendered_fps` (images que le jeu rend), `frame_ms`, `low1_fps` (le 1 % low, dans la même unité que
`fps`), `cpu_ms`, `gpu_ms`, `gpu_busy_percent`, `limited_by` (`cpu`, `gpu`, `vram`, `memory`, `display` ou
`unknown`), `vram_used_mb`, `vram_budget_mb`, `ram_private_mb`, `shaders` (`state` `idle` ou `compiling`,
`pending`, `compiled`), `upscaler` (`name`, `mode`, tailles de rendu et de sortie, `frame_generation`,
`chain`), `console`, `age_ms` (l’âge des chiffres). Une valeur que le moteur ne connaît pas est `null`. `--watch`
affiche une ligne toutes les `--interval` secondes (1 par défaut) jusqu’à la fin du jeu ou jusqu’à `--count` lignes.

## Ce PC, plantages et journaux

- `doctor` donne une ligne `check` par vérification : `id`, `label`, `status` (`ok`, `warn`, `fail`, `unknown`), `value`, `fix`
  (que faire, quand il y a quelque chose à faire). Les vérifications sont celles de Paramètres › Ce PC : la carte (Direct3D 12,
  Shader Model 6.6, mesh shaders, DXR, mémoire vidéo), Resizable BAR (avec les étapes du firmware pour cette carte mère), le
  pilote et son âge, la mémoire, si elle tourne sous sa vitesse nominale (XMP/EXPO) et si elle tourne en single channel,
  le fichier d’échange, les disques des
  jeux et du cache (un disque dur est signalé), l’espace libre, le délai du pilote graphique (TDR), la planification GPU
  accélérée par le matériel, le mode Jeu de Windows, le mode de gestion de l’alimentation, le mode d’alimentation de Windows et la batterie, la fréquence de rafraîchissement de
  l’écran principal et, avec deux cartes graphiques, celle où il est branché, les programmes connus
  pour entrer en conflit (outils de remappage des touches, overlays), les instructions du processeur, Common Controls 6. Le
  résultat les compte (`ok`, `warn`, `fail`, `unknown`, `verdict`).
- `crash list` donne une ligne `crash` par rapport, du plus récent au plus ancien (20 par défaut) : `id`, `at`, `game` (quand une partie de la
  bibliothèque correspond), `cause`, `module` (le module fautif), `summary`, `rule` (une cause connue : `amd-compiler`,
  `rtss-frame-generation`, `frame-generation`, `overlay`, `instruction`, `direct3d`, `driver`), `frozen`. `crash show <id>`
  ajoute `exit` (le code d’exception), `offset`, `engine`, `hints`, `steps` (la correction connue) et `report` (les 200
  premières lignes du rapport).
- `logs` donne `source`, `file`, `lines` (les dernières lignes, selon `--tail`), `truncated`, `exists`.
- Chaque chemin est masqué : le dossier de Indica devient `%COROQ%`, le profil `%USERPROFILE%` ; les noms de
  l’utilisateur et du PC sont retirés.

## Changements : paramètres, sauvegardes, mods, shaders, touches

Chaque changement est d’abord planifié, puis montré avec sa question : dans la fenêtre de terminal où la commande a été tapée, ou
dans le dialogue de consentement de Indica (refuser est le choix par défaut ; sans réponse dans le délai que le joueur a choisi,
120 s par défaut, c’est un refus, code 7). Il est ensuite fait exactement comme montré : si ce qu’il changerait a bougé après la
question (le fichier de paramètres du jeu, l’instantané, la liste des mods), rien n’est fait (code 7, `consent_refused`). Un
changement qui ne peut pas s’exécuter est refusé avant toute question. La question va sur la sortie d’erreur : la sortie ne
contient que ce que la commande écrit, en lignes JSON avec `--json`.

| Commande | Refusé avant la question | Sauvegarde | Résultat |
| --- | --- | --- | --- |
| `settings set <game> k=v...` | pour un agent, un moteur tourne (`engine_running`) ; une clé absente du catalogue ; une valeur non proposée ou une contrainte rompue (`value_not_offered`) ; une variable du moteur (`forbidden_variable`) ; le fichier tenu par un autre programme | le `graphics.json` du jeu dans `agent\backups\<game>\<id>.json` (`settings restore <game> --backup <id>` le remet) | `mode: "set"`, `game`, `changed`, `backup`, `imposed` (clés qu’une variable remplace pour le moment), `next_start` (clés que le jeu en cours prendra à son prochain lancement), `not_offered` (valeurs que cette carte ne prend pas) |
| `settings reset <game>` | pour un agent, un moteur tourne ; Indica n’a pas encore lu ce PC | la même | `mode: "reset"`, `game`, `changed` (les valeurs conseillées), `backup` |
| `recommend <game> --apply` | pour un agent, un moteur tourne ; rien à changer (code 0, `changes: 0`, pas de question) | la même | `mode: "apply"`, `changed`, `skipped` (les choix propres du lanceur, console et budgets, laissés tant que sa fenêtre est ouverte), `backup` |
| `saves snapshot <game>` | un moteur tourne ; pas encore de sauvegardes | — | `mode: "snapshot"`, `id` |
| `saves restore <game> <id>` | un moteur tourne ; pas d’instantané de ce nom (code 3) ; un instantané endommagé | les sauvegardes actuelles, dans un instantané `beforeRestore` | `mode: "restore"`, `restored`, `backup` |
| `mods add <path>` | ce n’est pas un chemin complet de ce PC (code 2, `bad_id`) ; rien à cet endroit (code 3) ; un lecteur réseau, ou un lien sur le chemin (`outside_root`) ; une archive, un fichier du dossier d’un jeu, le nom d’une des bibliothèques de Indica, un fichier que le jeu ne peut pas charger, un chargeur que Indica n’a pas, un autre fichier du même nom sans `--replace` (code 6) ; la fenêtre est ouverte ; un moteur tourne ; déjà là et activé (code 0, pas de question) | le fichier remplacé, dans `mods\removed` | `mode: "add"`, `action`, `name`, `to`, `files`, `replaces`, `needs`, `set_aside` |
| `mods enable\|disable <name>` | pas de mod de ce nom (code 3) ; un `.asi` que ScriptHook ou un autre chargeur doit lancer, ou un fichier que le jeu ne peut pas charger (code 6) ; la fenêtre du lanceur est ouverte (`window_busy` : elle garde la liste) ; un moteur tourne ; déjà dans cet état (code 0, pas de question) | — | `name`, `enabled` |
| `shaders clear <game>` | la fenêtre est ouverte ; un moteur tourne | — | `mode: "clear"`, `console`, `cleared_mb` |
| `controls import -` | ce ne sont pas les sections des touches (`keys`, `keys.*`, `pad`, `mouse`, `sticks`, `on_foot`, `steering`, `dualsense`, `prompts`) ; pour un agent, un moteur tourne | chaque fichier de touches dans `agent\backups\controls\<date>\` | `status`, `files`, `entries`, `backup` |
| `stop-game` | aucun jeu ne tourne (`game_not_running`) ; pour un agent, un programme en plein écran (`player_busy_fullscreen` : le joueur est en train de jouer) | — | `game`, `status` (`stopped`, ou `asked` s’il ne s’est pas terminé en 40 s) |

Les paramètres et les touches sont dans les fichiers que lisent et écrivent les pages du lanceur et le menu F10 du jeu : un jeu en
cours les prend dans la seconde, comme s’ils y avaient été changés, et la page ouverte les montre. Une remise à zéro garde la
console, l’écran, la sortie audio et la langue, comme le bouton de la page.

`recommend` sans `--apply` donne une ligne `change` par changement : `key` (le nom du catalogue), `from`, `to`, `reason`
(`vram`, `ram`, `rebar`, `nvidia`, `family`, `laptop`, `measured`, `estimated`, `unmeasured`, `display`),
`why` (la raison en mots), `proposal` (un choix plus léger proposé sur les petites cartes, jamais appliqué par `--apply`),
`launcher` (un choix du lanceur, pas de `graphics.json`). `vram` donne `estimate_mb`, `budget_mb` (88 % de la
carte, ou la limite que vous lui avez choisie si elle est plus basse), `card_mb`, `fits`, `verdict` (`fits`, `tight`,
`over`), `headroom_mb`, `parts` (ce qui pèse : la console, la sortie, Ray Reconstruction, la génération d’images...),
`flagged`, `below_minimum`, `console`, `output`, `settings` (les valeurs `--set` essayées).

## Mods : vérifier, ajouter, état

```powershell
coroq-cli mods check "%USERPROFILE%\Downloads\Mon mod"
coroq-cli mods add "C:\Mods\light.dll" --dry-run
```

Donnez le chemin complet : il commence par une lettre de lecteur, ou par `%USERPROFILE%`, `%APPDATA%` ou `%LOCALAPPDATA%`,
que Indica lit lui-même. Pour savoir ce qu’est chaque sorte de mod, voir [Mods](mods.fr.md).

`mods check` ne lance rien : il ne fait que lire les fichiers. Il donne une ligne `mod_file` pour chaque `.dll` et `.asi` :

| Clé | Valeur |
| --- | --- |
| `file`, `version`, `bytes` | le fichier, sa version et sa taille |
| `kind` | `mod` ; `script` (un `.asi` que Indica charge) ; `hook` (un script hook) ; `plugin` (un `.asi` que son chargeur doit lancer) ; `not_64_bit`, `not_a_library` (le jeu ne peut pas le charger) |
| `loads` | si Indica peut le charger lui-même |
| `entry` | le point d’entrée d’un script hook |
| `loader`, `loader_installed` | ViceHook ou ScriptHook s’il est fait pour l’un d’eux, et si celui-ci est parmi les script hooks de Indica |
| `place`, `folder` | où il va : `mods` (le dossier des mods), `own_folder` (il reste où il est), `loader` (le dossier de son chargeur), `none` (`mods add` ne le prendrait pas) |
| `needs` | les bibliothèques qu’il demande et qui ne sont pas sur ce PC |
| `windows_name` | il porte le nom d’une bibliothèque de Windows : il a été fait pour être posé à côté d’un jeu |
| `draws` | les signes qu’il dessine par-dessus le jeu |
| `in_mods_folder`, `enabled` | si un mod de ce nom est dans le dossier des mods, et activé |
| `say` | tout cela en quelques mots, en anglais |

Le résultat compte les script hooks et les autres fichiers du dossier, et nomme les programmes qui s’y trouvent (`programs`).
Un dossier est lu sur 4 niveaux, 400 fichiers et 512 Mo au plus ; `cut` dit s’il y en avait davantage.

`mods add` choisit quoi faire d’après le fichier :

| `action` | Ce qu’elle fait |
| --- | --- |
| `copy` | un mod : copié dans le dossier des mods et activé |
| `use` | un script hook : utilisé là où il est, et activé |
| `copy_folder` | un dossier qui contient un seul script hook : copié en entier dans le dossier des mods, son script hook activé |
| `plugin` | un `.asi` fait pour un chargeur du dossier des mods : copié là où ce chargeur le lit |
| `enable` | le même fichier est là, mais désactivé : activé |
| `none` | rien à faire |

La commande ne télécharge rien, n’ouvre aucune archive, et n’écrit que dans le dossier des mods et dans les paramètres de
Indica. Elle ne prend rien dans le dossier d’un jeu, ni rien qui porte le nom d’une des bibliothèques de Indica. Elle ne
remplace jamais un autre fichier sans `--replace` ; l’ancien va alors dans `mods\removed`, et l’onglet **Mods** peut le
remettre (le mod d’un chargeur revient dans le dossier des mods : remettez-le vous-même dans celui du chargeur).
`--dry-run` donne la même ligne, avec `blocked` (`window_busy`, `engine_running`) si ce n’était pas possible maintenant.
Ici, `needs` nomme les bibliothèques qui manqueraient là où va le mod : seul le fichier que vous nommez est copié, pas
ceux qui sont à côté.

`mods status` lit le journal de la dernière partie : une ligne `mod_state` par mod, avec `state` (`loaded`,
`left_to_loader`, `failed`, `conflict`, `not_in_last_start`, `off`, et `unknown` quand le journal d’une longue partie n’a
plus son début), `why`, `needs`, et `said`, les mots mêmes du journal. Son résultat donne
`last_start`, `running` et `session_log` : quand ce dernier est faux, **Journal de la partie** est désactivé dans
Paramètres › Confidentialité, et ce que disent les lignes vient d’un lancement plus ancien.

## Notes de version hors ligne

```powershell
coroq-cli changelog
coroq-cli changelog 1.2.7 --lang fr --json
coroq-cli changelog --help --lang en
```

`changelog` lit les notes livrées à côté de `Indica.exe` (`changelog.json`), ou la copie du dossier de données quand elle
contient une version plus récente. Il cherche la version installée, exactement. Si cette version est absente, il rend la
première version des notes (la plus récente d’abord). Une version donnée doit correspondre exactement. Utilisez `X.Y.Z` ou
`X.Y.Z-test.N`, sans `v` devant. La commande vérifie de nouveau le format et le canal à chaque lecture. Elle ne télécharge
jamais de notes et n’écrit jamais la copie.
Une demande venue d’un agent passe les vérifications habituelles des lectures, y compris l’exigence de session. La commande n’existe
que dans la ligne de commande. Le [guide MCP](mcp.fr.md) liste les outils et les ressources offerts aux agents.

Les notes sont dans la langue du lanceur, sauf si vous donnez `--lang` avec `en`, `fr`, `es`, `de`, `it`, `pt-BR` ou `ru`.
Une traduction absente se replie sur l’anglais, puis sur la première traduction disponible. Le texte commence par la
version rendue, la date et la langue réelle, suivies des sections non vides. L’aide existe en anglais et en français.

`--json` émet un événement `changelog` avec `schema`, `command`, `version`, `date` (AAAA-MM-JJ ou null), `language`
(`und` pour une balise non reconnue) et `groups`. Chacun de `new`, `improved`, `fixed` et `known` est un tableau de 40
entrées au plus, de 400 caractères au plus chacune. Les liens sont masqués et les lignes contenant des séparateurs de chemin sont omises.
L’événement final `result` répète la version rendue. Ni points forts ni images ne sont inclus.

Un échec d’accès au profil rend 1. Des arguments invalides rendent 2. Aucune note, une version absente ou aucune note
utilisable rend 3 (`not_found`).
Une copie mal formée, d’un autre canal, trop grosse ou un lien est écartée au profit des notes livrées. Sans notes
livrées, elle rend 6, sans notes (`too_large`, `outside_root`), tout comme une version invalide (`bad_id`).
Avec `COROQ_CLI_CHANGELOG=0`, la commande disparaît de la liste, de l’aide et du schéma, et est refusée comme inconnue.
Elle est activée par défaut.

## Codes de sortie

Les numéros ne changent pas : les scripts qui les lisent continuent de marcher. Chacun a une famille, le premier mot des
codes d’erreur qui s’y terminent.

| Code | Famille | Sens |
| --- | --- | --- |
| 0 | | terminé |
| 1 | `failed` | échec (le jeu a planté, un passage a échoué, une partie d’un balayage a échoué) ; le code d’erreur nomme ce qui a échoué, comme `start.not-started` ou `prepare.failed` |
| 2 | `usage` | arguments erronés, profil inconnu, trajet de mesure que ce paquet n’a pas (`COROQ_BENCH_ROUTE`), ou `COROQ_PROFILE_DIR` qui n’est pas le chemin complet d’un dossier : le profil habituel n’est pas ouvert à sa place |
| 3 | `missing` | jeu, passage, capture, profil, rapport de plantage, instantané, mod ou notes de version introuvable ; aucun jeu ne tourne (`live`, `stop-game`) |
| 4 | `busy` | occupé : un moteur tourne, la fenêtre du lanceur est occupée, le joueur est en plein écran, ou le PC est occupé ailleurs |
| 5 | `stopped` | interrompu (shaders en pause, un passage ou un balayage arrêté, `stop`, un lancement depuis Steam, les bornes de la tâche) |
| 6 | `refused` | refusé (le benchmark ne peut pas tourner ici, un profil refusé, un balayage qui ne peut rien dire, agents coupés) |
| 7 | `consent` | consentement absent ou refusé (le dialogue du joueur, ou « Voir les captures » coupé) |
| 8 | `quota` | n’est plus donné : les résultats restent sur ce PC |

Le moteur, `native\coroq-engine.exe`, garde ses propres numéros : 1 `start`, 2 `host`, 3 `crash`, 4 `gpu`, 5 `hang`,
6 `memory`, 7 à 9 `prepare`, et 1313817424 (`0x4E4F4350`) `host` quand le processeur n’a pas les instructions dont il a besoin.
`coroq-cli play` se termine par 1 quand le moteur s’arrête sur une erreur, et son code d’erreur nomme la famille du moteur
(`gpu.device-lost` pour 4, par exemple) ; `coroq-cli launch` se termine aussi par 1 et donne le numéro propre du moteur sous `exit`
dans son résultat.

`COROQ_PROFILE_DIR` donne au lanceur, à `coroq-cli` et à Indica Setup un autre dossier que le profil habituel, pour des essais. Elle
prend le chemin complet d’un dossier ; toute autre valeur est refusée. Le moteur lancé à la main n’utilise pas ce dossier : il lit
et écrit le profil habituel.

## Erreurs et raisons

Une erreur nomme un code, `famille.motif`, en minuscules avec des traits d’union. Un code ne change plus une fois publié.

```text
error[missing.run]: No such run: run:20261209-120000 (see "results list")
  fix    Run coroq-cli results list for the ids.
  more   coroq-cli explain missing.run
exit 3 (missing)
```

- La première ligne dit ce qui s’est passé. `where` nomme le fichier ou le dossier en cause, quand il y en a un.
- `fix` est le geste qui répare ; `more` est une commande à copier.
- La dernière ligne, le code de sortie et sa famille, ne s’affiche que dans un terminal. Dans un journal, les premières
  lignes suffisent.
- Les couleurs suivent le terminal : `error` et le code en rouge, les libellés en cyan, la commande en gras, la ligne de
  sortie atténuée. `--color never`, ou la variable `NO_COLOR`, les coupe ; sans terminal, il n’y en a pas.

`coroq-cli explain <code>` dit ce que signifie un code et comment le réparer ; `coroq-cli explain` liste tous les codes avec leur
numéro de sortie, et `coroq-cli schema --json` les donne sous `error_codes` et `exit_families`.

Avec `--json`, une erreur tient en une ligne : `{"event":"error","message":"...","reason_id":"...","error_code":"..."}`
(`reason_id` seulement quand le refus en a un). Un agent lit le `reason_id` ou l’`error_code`, jamais le message.
La liste des valeurs de `reason_id` est fermée :

| reason_id | Quand |
| --- | --- |
| `agent_disabled` | Les agents IA sont coupés (Paramètres › Agents IA) : toute tâche et toute lecture avec `--origin agent`, le schéma excepté. |
| `agent_unavailable` | Les agents IA sont fermés sur ce PC (`COROQ_MCP=0`). |
| `consent_refused` | Le joueur a refusé, ou n’a pas autorisé les agents à voir les captures. |
| `consent_timeout` | Pas de réponse dans le délai (120 s par défaut ; le joueur choisit de 60 à 300 s) : un refus. |
| `on_battery` | Le PC est sur batterie. |
| `player_busy_fullscreen` | Un programme est en plein écran (un jeu, une présentation). |
| `session_locked` | La session Windows est verrouillée, ou n’a pas d’écran où demander. |
| `pc_busy` | Le processeur est occupé à plus de 15 % ailleurs. |
| `window_busy` | La fenêtre du lanceur est occupée par un jeu ou un benchmark : elle ne s’efface pas. |
| `prep_running` | Des shaders sont en préparation : attendez avec `status <game> --wait-prep`. |
| `engine_running` | Un moteur tourne. |
| `prep_incomplete` | Les shaders du jeu ne sont pas tous prêts : le benchmark d’un agent les attend. |
| `first_screens` | N’est plus donné : le benchmark démarre seul un jeu neuf, écrans d’accueil passés (`status` dit `true`). |
| `value_not_offered` | Une valeur que ce PC ou ce paquet ne propose pas (DLSS sans carte NVIDIA, par exemple). |
| `forbidden_variable` | Une variable du moteur a été donnée : aucune n’est offerte à un agent. |
| `heavy_instrumentation` | Une variable d’instrumentation lourde est définie dans l’environnement : le benchmark se mesurerait lui-même. |
| `budget_exceeded` | La tâche dépasserait, ou a dépassé, ses bornes (24 parties, 90 min, ou celles, plus basses, du joueur). |
| `player_wants_to_play` | Le joueur a lancé un jeu depuis Steam : la tâche lui a cédé la place. |
| `quota_local` | N’est plus donné : les résultats restent sur ce PC. |
| `quota_server` | N’est plus donné : les résultats restent sur ce PC. |
| `intake_refused` | N’est plus donné : les résultats restent sur ce PC. |
| `intake_not_ready` | N’est plus donné : les résultats restent sur ce PC. |
| `not_found` | Pas de passage, de capture, de profil, de partie, de jeu, de trajet de mesure ou de notes de version en cache de ce nom. |
| `bad_id` | Pas un identifiant de ce genre. |
| `outside_root` | Un chemin hors du dossier de Indica, ou passant par un lien. |
| `too_large` | Un fichier au-dessus de sa limite (résultats 2 Mo, une image 16 Mo, une entrée 64 Ko, des notes de version 2 Mo). |
| `not_comparable` | Deux passages d’un autre parcours, d’une autre sauvegarde, version, pilote, console ou sortie. |
| `no_job` | Aucune tâche d’agent en cours. |
| `profile_changes_disabled` | `COROQ_CLI_PROFILE_CHANGES=0` : les changements de profil et de paramètres sont refusés avant toute question. |
| `output_disabled` | `COROQ_CLI_BENCH_OUTPUT=0` : `bench` et `launch --profile` sont refusés. |
| `job_store_unavailable` | Le dossier de la tâche n’a pas pu être réservé dans `agent\jobs` (30 tâches en cours, ou un dossier refusé). |
| `permission_off` | Le joueur a coupé ce genre de demande pour les agents IA (Paramètres › Agents IA, Ce que les agents peuvent faire). |
| `game_not_running` | `live` ou `stop-game` alors qu’aucun jeu ne tourne. |
| `not_for_agents` | Une commande pour le joueur seulement (`open`), donnée par un agent. |

## Ce qu’il affiche : JSON (`--json`)

Un objet JSON par ligne sur la sortie standard, chacun avec un `"event"`, le dernier étant `result` (ou `error`) :
`start`, `progress`, `reading` et `read` (prepare et warmup : la passe cachée commence, puis se termine avec son `status`
`done`, `paused` ou `failed`, `seconds`, `pipelines`, le `exit` du moteur), `started`, `step` (une partie d’un balayage),
`game` (une partie d’une matrice, et les jeux de `list`), `plan` (une matrice), `job` (la tâche d’un agent : son `job_id`), `warning`,
`notice` (le message propre du lanceur, dans sa langue), `setting` (paramètres), `config`, `status`, `schema`, `changelog`, `run`
(results list), `session`, `shot`, `profile`, `live`, `change` (recommend), `check` (doctor), `crash`, `save`, `mod`,
`mod_file` (mods check), `mod_state` (mods status), `shaders`, `result`, `error`. `start` et `result` portent `"schema": 1` : à l’intérieur,
des champs sont ajoutés, jamais renommés, retirés ni changés de sens. `coroq-cli schema --json` liste les clés de chaque ligne.
Sans `--json`, les erreurs vont sur la sortie d’erreur. Redirigées (un tube, un fichier), les deux sorties sont en UTF-8 sans marque d’ordre des octets.

Résultat de **bench** : `schema`, `command` (`"bench"`), `mode` (`"run"`), `game`, `console`, `profile`, `status`
(`complete`, `incomplete`, `failed`, `not_run`), `failure`, `failure_cause`, `failure_code` (le code stable du benchmark : `scenario_error`
quand il a arrêté lui-même le vol, `camera_not_on_route` compris, `startup_timeout`, `scenario_timeout`, `frames_stalled`,
`game_exited`, `hook_not_loaded`…), `folder`, `route`, `warmup_pass`, `zones`
(un objet par zone : `zone`, `part`, puis les chiffres), `overall` (les chiffres de toutes les zones mesurées).

Chiffres : `fps` (images que le jeu lui-même rend par seconde ; celles de Indica Flow et de la génération d’images exclues), `low1` (son 1 % low),
`p50`, `p95`, `p99` (temps par image, ms), `over100` (images de plus de 100 ms), `worst` (ms), `samples`, `displayed` (images
affichées par seconde avec la génération d’images ou Indica Flow, sinon null), `rendered_fps` et `rendered_low_1pct_fps` (les images du
jeu et celles de Indica Flow ensemble, comme dans la fenêtre ; sans Indica Flow, les mêmes que `fps` et `low1`). Ce sont les
statistiques propres du benchmark.

## Les paramètres que connaît la ligne de commande

`settings` liste les paramètres des pages de jeu du lanceur qui sont gardés dans le `graphics.json` du jeu, sous les noms que
donnent les pages. Une clé est celle du catalogue (`upscaler_mode`, `gamma`) ou, pour les paramètres venus depuis, leur place
dans le fichier (`display.shape`, `audio.volume`, `rain_fix`). Chaque ligne donne `choices` (ses valeurs) ou `range` (son plus
petit et son plus grand nombre), `default`, `applies` (`now` tout de suite, `reset` après une courte pause, `start` au prochain
lancement), `scope` (`graphics`, `title` pour les paramètres propres du titre, `engine` pour ceux venus depuis) et `agent`
(`bench` : un benchmark peut le faire varier ; `set` : on le change, et seul `--sweep` fait varier les interrupteurs de F10 ;
`no` : rien ne le lit dans le jeu).

- `key=default` laisse Indica choisir, comme le bouton de remise à zéro du paramètre. `settings get` répond `default` pour un
  paramètre que personne n’a choisi, et liste à part les valeurs du fichier qu’il ne peut pas lire (`refused`). `rr_model` a
  une valeur nommée `default` : c’est `rr_model=auto` qui le remet à son défaut.
- `true` et `false` sont pris pour `on` et `off`, `fullscreen` pour `display.mode=borderless` ; `display.width` et
  `display.height` vont ensemble.
- La langue, l’écran et la sortie audio se choisissent dans la fenêtre du lanceur. Les touches, les manettes et le panneau F9 sont
  gardés dans `overlay.toml` ; `controls export` et `controls import` lisent et écrivent les sections des touches.
  Dans `keys`, `"layout": "pc"` est la disposition Standard PC ; sans elle, une touche non listée est celle de Jeu d’action.

## Balayage : quels paramètres changent les performances

`bench <game> --sweep <setting>` mesure chaque valeur d’un paramètre (`settings` les liste ; `--values` en garde
quelques-unes, `default` étant la valeur propre du jeu). Il prend les paramètres dont `agent` vaut `bench` et les
interrupteurs de F10 qui ont des mots, comme `middle_image` (Indica Flow) :

1. La référence, ce sont les paramètres du jeu, ou ceux du profil. Sa propre valeur n’est pas balayée : la référence la mesure.
2. Les parties, dans l’ordre : la référence, chaque valeur, la référence de nouveau (`--reference-runs 3` à `5` ajoute des passages de
   la référence, répartis entre les valeurs ; `--reference-runs 1` la joue une seule fois, en premier : les changements
   arrivent sans verdict). Chaque partie est un nouveau lancement du jeu : elle démarre à froid, survole les zones (1 et 2
   sauf si `--zones` dit autre chose), avec ce seul paramètre changé dans sa propre copie des paramètres. Contrairement au
   « Test GPU » et au « Test CPU » de la fenêtre, un balayage ne change aucun de vos autres paramètres : Indica Flow reste
   comme vous l’avez réglé.
3. Le **bruit** est mesuré, jamais supposé : l’écart de la référence sur ses passages complets, (max − min) / moyenne pour
   `fps`, `low1` et les deux chiffres rendus, max − min pour `over100`. Il faut deux passages complets de la référence ;
   avec moins, chaque verdict est `unknown`.
4. Le changement de chaque valeur par rapport à la moyenne de la référence donne son `verdict` : `no_measurable_effect` (sans effet mesurable) quand chaque changement reste
   dans le bruit, `effect` quand un changement le dépasse, `unknown` quand son passage ou le bruit manque, `skipped` (avec
   `reason`) quand le moteur n’a pas pris cette valeur ici, `not_run` quand le balayage s’est arrêté avant elle.
5. `possibly_placebo` est vrai quand chaque valeur mesurée est `no_measurable_effect`, faux quand une a un effet, null
   sinon. Seules les performances sont mesurées : comparez les images avant de dire qu’un paramètre est un placebo.

Avec `middle_image`, une valeur dont la partie n’a dessiné aucune image de Indica Flow le dit (`reason`) : les chiffres
n’en mesurent alors rien.

Un balayage est refusé (code 6) quand le paramètre ne peut pas s’appliquer sous la référence (par exemple `upscaler_mode` sans
DLSS, FSR ni XeSS : donnez un `--profile` qui en a un), ou quand il est imposé par une variable d’environnement. Un
interrupteur ne se balaie que par une commande tapée par une personne, sans `--dry-run`. Chaque partie se charge en environ une minute
et demie : un balayage de trois valeurs (cinq parties) prend environ vingt minutes.

Résultat : `schema`, `command`, `mode` (`"sweep"`), `game`, `console`, `profile`, `setting`, `folder`, `zones`, `status`
(`done`, `interrupted`, `failed`), `reference` (`value`, `runs`, `complete`, `fps`, `low1`, `over100`, `noise` :
`fps_pct`, `low1_pct`, `over100`, `rendered_fps_pct`, `rendered_low_1pct_pct` ; puis `rendered_fps`,
`rendered_low_1pct_fps`), `values` (un objet par valeur : `value`, `status`, `fps`, `low1`, `over100`, `displayed`,
`fps_pct`, `low1_pct`, `over100_delta`, `verdict`, `reason`, `folder`, `rendered_fps`, `rendered_low_1pct_fps`,
`rendered_fps_pct`, `rendered_low_1pct_pct`), `possibly_placebo`. Chaque ligne `step` a `step`, `steps`, `reference`,
`value` et les champs du passage d’un résultat de bench. Avec Indica Flow, le texte donne les images rendues, leur 1 % low
et combien d’entre elles sont celles du jeu.

## Matrice : plusieurs paramètres dans une tâche

`bench <game>` avec `--set`, `--matrix` ou `--matrix-file` planifie une tâche de plusieurs parties :

- **La base** est constituée des paramètres du jeu (ou du profil), avec chaque `--set key=value`. **Les facteurs** sont les
  paramètres dont les valeurs changent : `--matrix "upscaler=dlss,fsr;upscaler_mode=quality,performance"`, ou un objet JSON
  (`{"upscaler":["dlss","fsr"]}`, ou `{"factors":{...},"set":{...}}`). Les clés sont celles du catalogue (les noms propres de
  graphics.json sont pris aussi : `dlss_mode`, `sharpen`) ; aucune variable du moteur n’est jamais prise (`forbidden_variable`). Un
  paramètre dont `agent` vaut `set` dans le catalogue n’est pas de ceux qu’une matrice fait varier : changez-le avec `settings set`,
  puis mesurez.
- **Les contraintes** sont des données (`settings --json`, `schema --json`, « requires ») : `upscaler_mode` et
  `upscaler_sharpening` demandent DLSS, FSR ou XeSS (le choix automatique compte) ; `render_scale` demande le mode d’upscaler personnalisé ; `frame_generator` demande la
  génération d’images ; `reflex=off` est impossible avec la génération d’images ; `taa=0` est maintenu à 1 sous DLSS, FSR ou XeSS. Une combinaison
  qui en rompt une, ou que ce PC ne propose pas, est ignorée avec sa raison.
- `--strategy oat` (le défaut) change un seul paramètre à la fois à partir de la base ; `grid` joue toutes les combinaisons
  (dans une limite).
- `--order interleaved` (le défaut) joue les combinaisons dans l’ordre donné ; `random` les mélange avec une graine
  (`--seed N`, notée dans le plan). Dans les deux cas, une **référence** (la base) ouvre la tâche, revient après chaque groupe de quatre
  valeurs et la ferme : le bruit et la dérive sont mesurés, jamais supposés. `--repeat N` joue chaque combinaison N
  fois.
- `--throwaway auto|on|off` : la première partie après la préparation des shaders, un changement de pilote ou de moteur tourne environ 3 % plus lentement.
  La tâche d’un agent commence toujours par une partie jetable, survolée et jamais mesurée ni envoyée (elle compte dans les bornes). Le
  script d’un joueur en joue une avec `auto` quand le compteur du jeu le dit ; avec `off`, son premier passage est marqué
  `first_after_prep` et laissé hors de toute comparaison.
- `--shots default|all|off` : les captures (12 au plus, telles que le moteur les prend).
- `--dry-run` affiche le plan (ligne `plan` : les parties, ce que chacune change, les ignorées, `estimated_s`, environ 4
  minutes par partie) et ne joue rien.
- **Bornes** : 24 parties et 90 minutes au plus par tâche (le joueur peut baisser les deux ; `--max-games` les baisse pour une
  tâche), la partie jetable et les références comprises. Un plan qui les dépasse est refusé (`budget_exceeded`) ; une partie dont la fin
  dépasserait les bornes ne démarre pas ; la tâche s’arrête à la borne même, la partie en cours terminée comme avec Échap (code 5,
  `budget_exceeded`). Une matrice peut jouer les parties planifiées et au plus 2 rejeux d’une mesure que le pilote a gâchée, dans
  la limite du joueur ; le dialogue de consentement montre les deux nombres. Un `--sweep` direct de plus de 24 parties est refusé
  (`budget_exceeded`) : réduisez `--values`.
- **Reprise** : `--resume sweep:<folder>` joue les parties d’une matrice pas encore complètes, sur ses propres zones et sa
  console. C’est une nouvelle tâche : celle d’un agent redemande au joueur. Avec un autre trajet, d’autres zones ou une
  autre console, elle est refusée (`not_comparable`).
- Une partie dont le pilote a pris plus de 0,5 cœur pendant ses vols (`driver_busy`) est rejouée une fois, dans les
  bornes : le second passage compte, les chiffres du premier restent dans `replaced`. Une partie qui attend le joueur dans le jeu (`needs_player`) est signalée, et arrêtée aux bornes.
- **Comparabilité** : la clé de chaque partie est le parcours et son tracé, la sauvegarde, les versions du lanceur et du moteur,
  le pilote de la carte, la console, la sortie et le mode de la mesure. Une partie d’une autre clé reçoit `unknown`
  (`not comparable`), jamais un verdict.
- **Dérive** : quand les références bougent toutes dans le même sens de plus du double de leur écart habituel, le PC a changé pendant que la tâche
  tournait : chaque verdict est `unknown` avec `reason: drift`.
- La tâche d’un agent mesure sans les panneaux (mesure pure) et marque chaque passage `origin: agent`, `automated: true`.

Résultat (`mode: "matrix"`) : `schema`, `command`, `mode`, `game`, `console`, `profile`, `origin`, `automated`, `job_id`,
`id`, `folder`, `status`, `reason`, `games_played`, `reference` (ses passages, ses chiffres et `noise`), `drift` (`fps_pct`,
`step_pct`, `monotonic`, `beyond_noise`, `references`), `comparable`, `values` (un objet par combinaison : `changes`,
`runs`, `status`, les chiffres, `fps_pct`, `low1_pct`, `over100_delta`, `verdict`, `reason`, `ids`),
`possibly_placebo`, `replaced` (chaque partie jouée deux fois : `index`, `reason` et les chiffres qui ne comptent pas). Le dossier de la matrice contient `matrix.json` (le plan et la mesure de chaque partie, écrits après chaque partie),
et un dossier par partie, `step-<n>\`.

## Résultats

- `results list` donne chaque passage, du plus récent au plus ancien, avec son identifiant, son état, ses chiffres, `zones` (chaque zone survolée : `zone`, `fps`,
  `low1`, `over100`, `worst` ; pour tout le passage, aussi `rendered_fps` et `rendered_low_1pct_fps`) et ses **marques** : `origin` (`window`,
  `cli` ou `agent`), `automated` (le passage d’une ligne de commande l’est toujours),
  `sweep` et `step`, `job_id`, `throwaway`, `first_after_prep`, `prep_incomplete`, `driver_busy`, `pc_busy`,
  `env_overrides`, `sendable`.
- `results show <id>` donne `results.json` (son résumé ; `--detail full` : tout), les paramètres appliqués
  (`bench-settings.json` ; avec `diagnostics: on` quand les diagnostics de la carte tournaient, `own_shaders: off` quand les shaders
  de Indica étaient en pause après une carte perdue, et `variables`, celles en `COROQ_` définies à la main), les marques, `pipelines.jsonl` compté (ses premières lignes avec `--detail full`), le nombre de
  captures et les fichiers du passage. Les chemins sont masqués (`%COROQ%`, `%USERPROFILE%`) ; un fichier de plus de 2 Mo est refusé
  (`too_large`).
- `results frames <id>` lit le `frames.csv` du passage : les temps par image par tranches de `--step-ms` (le plus bas, la moyenne, le plus haut),
  un histogramme, chaque saccade de plus de 50 et de 100 ms avec sa zone et sa phase, les fréquences de la carte (`gpu-clocks.csv`) et les
  lignes de la sonde (`probe.csv`) sur la même horloge (secondes depuis le premier vol mesuré). `--zone` garde une zone ;
  `--limit N [--offset N]` pagine les images elles-mêmes (`next_offset`).
- `results compare <a> <b>` refuse deux passages qui ne sont pas comparables (code 6, `not_comparable`) ; sinon il donne les
  changements et un verdict seulement au-delà de l’écart connu entre deux passages identiques (1 % à chaud, 3 % à froid). Les références propres d’un balayage ou
  d’une matrice mesurent mieux le bruit. `differences` donne les paramètres qui changent ; `settings_known` vaut `false`
  quand l’un des deux vient d’une version qui ne les notait pas tous.
- `sessions list|show` lit `sessions\<name>\session-results.json`.

## Captures

- `shots list <id>` liste les captures du passage (`shots\shots.json`) : `name` (`zone<Z>-<hh>h-q<K>`), `zone`, `pass`,
  `checkpoint`, `hour`, taille.
- `shots get <id> <name> [--max-width 1280] [--crop x,y,w,h] [--inline]` écrit une copie dans `agent\view\` (1568 pixels
  de large au plus ; le recadrage est en pixels de l’original, large de 1920) et donne son nom de fichier ; avec `--inline`, la copie arrive
  dans la réponse (`data`, base64) et rien n’est écrit.
- `shots pair <a> <b>` apparie les captures de deux passages par zone, heure et point.
- `shots get` et `shots pair` ne marchent que si le joueur a activé « Voir les captures », quelle que soit la commande qui
  s’exécute (code 7 sinon).

Chaque fichier que la ligne de commande lit ou écrit reste dans le dossier du lanceur (`benchmarks`, `sessions`, `games`,
`presets`, `agent`, `cli`) : un chemin passant par un lien, une jonction, un partage ou un périphérique, ou avec une partie `..`, est refusé
(`outside_root`) avant que rien ne soit ouvert. Un fichier est ouvert pour lui-même, jamais par un lien, et son chemin final, tel que
Windows le résout, doit être celui demandé ; un fichier qui a un autre nom pour ses données (un lien physique) n’est ni lu ni
écrit ; les dossiers où l’on écrit restent ouverts jusqu’à la fin de l’écriture. Un dossier Indica qui est lui-même un lien n’a
pas de racine : tout est refusé.

Trois interrupteurs, activés par défaut : `COROQ_CLI_CREATE_DIRS=0` ne crée aucun dossier, `COROQ_CLI_PROFILE_CHANGES=0` refuse
`profile save`, `profile delete`, `settings apply`, `settings restore`, `settings set` et `settings reset` avant toute
question, et
`COROQ_CLI_BENCH_OUTPUT=0` refuse `bench` et `launch --profile`.

## Agents IA

Le serveur MCP passe l’option cachée `--origin agent` et le `--owner` propre à sa session. Alors :

- Les agents IA sont activés par défaut (Paramètres › Agents IA, Autoriser les agents IA ; une installation plus ancienne qui n’a jamais choisi l’est aussi, un
  joueur qui les a coupés les garde coupés ; `COROQ_MCP=0` les ferme) : coupés, toute commande sauf `schema` et `version` est
  refusée (`agent_disabled`), rien n’est lu ni écrit.
- Ce que les agents peuvent faire, par famille, chacune activée par défaut sauf les captures : les lectures, les changements de paramètres (et de touches), la
  préparation des shaders (et le vidage du cache), les benchmarks, le démarrage et l’arrêt du jeu, les sauvegardes, les mods, les captures montrées à
  l’agent. Une famille coupée est refusée avant toute question (`permission_off`). « Lire sans demander à chaque fois » (activé par
  défaut) : coupé, chaque lecture d’un agent demande d’abord au joueur, comme un changement.
- Une session ne voit et n’arrête que ses propres tâches : `status --job <id> [--cursor N] [--wait S]` (l’état de la tâche et ses
  événements après le curseur, attendus jusqu’à S secondes), `stop --job <id>`. Le `coroq-cli stop` du joueur arrête
  la tâche qui tourne, quelle qu’elle soit.
- Chaque tâche (un benchmark, des shaders à préparer, `launch`, `settings apply`, `settings restore`), chaque changement de la liste
  ci-dessus et chaque profil enregistré ou supprimé demande d’abord au joueur, dans le dialogue propre de Indica : le jeu, les paramètres
  changés (ceux d’un profil, tels que montrés, sont ce qui entre), les parties et les minutes, et que le jeu prend l’écran.
  Refuser est le choix par défaut ; sans réponse dans le délai que le joueur a choisi (120 s par défaut, de 60 à 300 s), c’est un refus (code 7).
- `launch` est offert à un agent comme une tâche (le joueur l’autorise ; le jeu est au joueur pour jouer) : sa tâche dure
  jusqu’à la fin du jeu, sans la borne des minutes ; `stop --job` la termine comme Échap puis Quitter.
- Refusé sans question : sur batterie, un programme en plein écran, la session verrouillée, le processeur occupé à plus de 15 %
  ailleurs, une variable d’instrumentation lourde dans l’environnement.
- Le processus du moteur n’hérite jamais des variables propres du moteur, de celles du benchmark, des profileurs du runtime .NET
  ni de la couche de compatibilité.
- Une fenêtre du lanceur au repos s’efface (`agent\agent-run.request`, 20 s au plus) et se rouvre sur sa page à la fin ; une fenêtre
  occupée par un jeu ou un benchmark refuse (`window_busy`), une fenêtre qui prépare des shaders refuse (`prep_running`).
- Pendant la tâche, un bandeau dit l’étape, les minutes restantes et propose Arrêter (masqué pendant qu’un vol est mesuré).
  Ouvrir Indica demande s’il faut arrêter la tâche ; un lancement depuis Steam l’arrête (`player_wants_to_play`).
- Chaque commande d’agent est écrite dans `agent\audit.jsonl` : la commande, ses arguments en bref (noms d’options,
  identifiants, nombres, clés de paramètres et valeurs proposées ; tout autre mot devient `<text>`), la réponse au consentement, le code de sortie, la durée. Paramètres › Agents IA l’affiche.

## Fichiers

Les résultats restent dans le dossier du lanceur, `%APPDATA%\Indica\benchmarks\` : un passage dans `<date>\` (son `results.json`, comme
celui de la fenêtre, son `frames.csv`, `cli-marks.json` pour le passage d’une ligne de commande), un balayage dans `<date>-sweep\` (`sweep.json`,
et un dossier par partie, `step-<n>\`), une matrice aussi dans `<date>-sweep\` (`matrix.json`). Le dossier propre des agents est
`%APPDATA%\Indica\agent\` : `profiles\`, `backups\` (les paramètres d’un jeu, `controls\` pour les touches), `view\`, `jobs\` (les
30 plus récentes), `audit.jsonl` ; le travail propre de la ligne de commande est dans `cli\`, retiré ensuite. Les chiffres en direct du moteur sont dans
`%APPDATA%\Indica\live\live.json` tant qu’un jeu tourne.

## Exemples

```powershell
coroq-cli list --json
coroq-cli status 1 --wait-prep --timeout 3600
coroq-cli warmup 1
coroq-cli bench 1 --zones 1,2 --json
coroq-cli bench 1 --sweep reflex --json
coroq-cli bench 1 --sweep middle_image --values off,on
coroq-cli bench 1 --sweep upscaler_mode --values "performance,ultra performance" --profile "4K RT" --reference-runs 3
coroq-cli bench 1 --set upscaler=dlss --matrix "upscaler_mode=quality,balanced,performance" --dry-run --json
coroq-cli results frames run:20261209-120000 --zone 2 --step-ms 250 --json
coroq-cli shots get run:20261209-120000 zone2-12h-q1 --crop 640,360,640,360
coroq-cli live --watch --count 10
coroq-cli recommend 1 --format table
coroq-cli settings set 1 upscaler=dlss upscaler_mode=quality
coroq-cli vram 1 --set frame_generation=2x --json
coroq-cli doctor --format csv > checks.csv
coroq-cli crash list --limit 5
coroq-cli logs --engine --tail 100
coroq-cli saves snapshot 1
coroq-cli mods disable reshade.dll
coroq-cli mods status --format table
coroq-cli controls export --json > keys.json
```

## Voir aussi

- [Serveur MCP de Indica](mcp.fr.md) : les mêmes commandes comme outils pour un client d’IA.
- [Benchmark et résultats](benchmark.fr.md) : le benchmark intégré dans la fenêtre du lanceur.
- [Fichiers de paramètres de Indica](settings.fr.md) : les clés de `graphics.json`.
