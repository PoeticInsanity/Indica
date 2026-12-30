# Serveur MCP de Indica

`Docs / Ligne de commande / coroq-cli mcp`

Connecter un client d’IA à Indica avec `coroq-cli mcp` : ce que fait le serveur, ses outils, et ce que le joueur garde.

**Sur cette page :** [Utilisation](#utilisation) · [Ce que c’est](#ce-que-c-est) · [Installer](#installer) · [Ce que le joueur garde](#ce-que-le-joueur-garde) · [Outils](#outils) · [Tâches longues](#tâches-longues) · [Images](#images) · [Ressources et prompts](#ressources-et-prompts) · [Les mods avec une IA](#les-mods-avec-une-ia) · [Erreurs](#erreurs) · [Exemple de session](#exemple-de-session)

English: [mcp.md](mcp.md)

## Utilisation

```powershell
coroq-cli mcp --install claude-desktop
coroq-cli mcp --print-config cursor
```

| Option | Ce qu’elle fait |
| --- | --- |
| sans option | Démarre le serveur sur l’entrée et la sortie standard. Le client d’IA le démarre d’après sa configuration. |
| `--print-config <client>` | Affiche l’entrée de Indica pour le client : son JSON, TOML ou YAML, ou, pour Claude Code, la commande qui l’ajoute. |
| `--install <client> [--yes] [--json]` | Écrit Indica dans le fichier de configuration MCP propre au client, après une sauvegarde de ce fichier à côté de lui. Demande d’abord `Write it? [y/N]` ; `--yes` répond pour vous. |
| `--uninstall <client> [--yes] [--json]` | Retire Indica de ce fichier, après une sauvegarde ; rien d’autre n’y change. |
| `--clients [--json]` | Chaque client : s’il peut être installé ou seulement affiché, son fichier, s’il est sur ce PC et si Indica s’y trouve. |

Clients : `claude-desktop`, `claude-code`, `cursor`, `vscode`, `windsurf`, `codex`, `gemini`, `lmstudio`, `opencode`, `zed`,
`continue`, `generic` (voir [Installer](#installer)).

Le serveur répond en JSON-RPC sur la sortie standard (voir [Ce que c’est](#ce-que-c-est)). Un outil en échec rend le
code de sortie du lanceur (voir [Erreurs](#erreurs)).

## Ce que c’est

`coroq-cli mcp` démarre un serveur MCP local pour un client d’IA.

- Transport : entrée et sortie standard seulement. Un message JSON-RPC 2.0 par ligne. Les journaux du serveur vont sur
  la sortie d’erreur.
- Aucun réseau : le serveur n’ouvre ni écoute ni socket. Un test du code source l’interdit.
- Versions du protocole, de la plus récente à la plus ancienne : `2025-11-25`, `2025-06-18`, `2025-03-26`, `2024-11-05`.
  Un client qui en demande une autre reçoit la plus récente.
- Aucun état propre. Chaque outil exécute une commande du lanceur : `Indica.exe --cli <commande> --json --origin
  agent`. Le lanceur est le `Indica.exe` à côté de `coroq-cli.exe`, jamais un autre.
- Le lanceur démarre avec un environnement nettoyé : `COROQ_*`, `BENCHMARK_*`, `COR_*`, `CORECLR_*`, `DOTNET_*` et
  `__COMPAT_LAYER` sont retirés.
- Le serveur n’ouvre aucun fichier. Le lanceur lit le dossier de Indica (`%APPDATA%\Indica`), et un mod qui est sur ce PC quand `check_mod` ou `install_mod` le nomme. Les identifiants sont vérifiés avant tout chemin,
  les liens sont refusés, et les dossiers du joueur sont masqués dans ce que reçoit l’IA (`%COROQ%`,
  `%LOCALAPPDATA%`, `%APPDATA%`, `%USERPROFILE%`).

La ligne de commande derrière chaque outil est décrite dans [cli.fr.md](cli.fr.md).

## Installer

1. Les agents IA sont activés par défaut : Paramètres › Agents IA › Autoriser les agents IA. Un joueur qui les a coupés
   les garde coupés ; la variable `COROQ_MCP=0` ferme la page, le serveur et toute commande d’agent
   (`agent_unavailable`), même avec un choix déjà enregistré.
2. Dans Paramètres › Agents IA, sous **Outils IA**, chaque client a sa ligne : **Connecter** écrit Indica dans le
   fichier de configuration propre au client une fois que vous confirmez (une sauvegarde du fichier reste à côté de lui,
   `<fichier>.indica-<date>.bak`, les trois plus récentes), **Déconnecter** l’en enlève, **Copier** copie l’entrée d’un client
   que Indica n’écrit pas. Redémarrez ensuite le client. La même chose depuis un terminal :

   ```powershell
   coroq-cli mcp --clients
   coroq-cli mcp --install cursor
   coroq-cli mcp --uninstall cursor
   coroq-cli mcp --print-config zed
   ```

| Client | `<client>` | Fichier écrit par `--install` | Entrée |
| --- | --- | --- | --- |
| Claude Desktop | `claude-desktop` | `%APPDATA%\Claude\claude_desktop_config.json` | `mcpServers.indica` : `command`, `args` |
| Claude Code | `claude-code` | `%USERPROFILE%\.claude.json` (portée utilisateur) | `mcpServers.indica` : `type: "stdio"`, `command`, `args`, `env` |
| Cursor | `cursor` | `%USERPROFILE%\.cursor\mcp.json` | `mcpServers.indica` |
| VS Code (Copilot) | `vscode` | `%APPDATA%\Code\User\mcp.json` | `servers.indica` : `type: "stdio"`, `command`, `args` |
| Windsurf | `windsurf` | `%USERPROFILE%\.codeium\windsurf\mcp_config.json` | `mcpServers.indica` |
| Codex CLI | `codex` | `%CODEX_HOME%\config.toml`, sinon `%USERPROFILE%\.codex\config.toml` | la table `[mcp_servers.indica]` |
| Gemini CLI | `gemini` | `%USERPROFILE%\.gemini\settings.json` | `mcpServers.indica` |
| LM Studio | `lmstudio` | `%USERPROFILE%\.lmstudio\mcp.json` | `mcpServers.indica` |
| OpenCode | `opencode` | `%USERPROFILE%\.config\opencode\opencode.json` | `mcp.servers.indica` : `type: "local"`, tableau `command` `[coroq-cli.exe, "mcp"]` |
| Zed | `zed` | aucun : affiché seulement | `context_servers.indica` (`source: "custom"`), à fusionner dans le `settings.json` de Zed |
| Continue | `continue` | aucun : affiché seulement | un bloc YAML `mcpServers:` pour `config.yaml` |
| Autre client | `generic` | aucun : affiché seulement | `name`, `transport: "stdio"`, `command`, `args` |

- Indica n’écrit le fichier d’un client que si le dossier propre à ce client existe (sinon code 3, `missing.client`).
  Il ne change que sa propre entrée `indica`, rien d’autre ; un fichier qui n’est pas du JSON simple (commentaires,
  virgules finales) est laissé tel quel et refusé (code 6, `refused.client-config`) : ajoutez l’entrée à la main à
  partir de `--print-config`.
- OpenCode est compté comme présent quand `%USERPROFILE%\.config\opencode` existe. Indica écrit `opencode.json` dans ce
  dossier avec l'entrée imbriquée `mcp.servers.indica` (`type: "local"`, tableau `command`), en conservant dans l'ordre
  toutes les autres clés et tous les autres serveurs ; une sauvegarde d'un fichier JSON simple existant reste à côté
  (`.indica-<date>.bak`, les trois plus récentes). Un `opencode.json` avec des commentaires ou des virgules finales est
  refusé comme tout fichier JSONC : modifiez-le à la main ou lancez
  `opencode mcp add indica --global -- "<coroq-cli.exe>" mcp`. Si `opencode.jsonc` se trouve à côté d'`opencode.json`,
  Indica refuse plutôt que de créer un fichier concurrent : modifiez `opencode.jsonc` à la main ou utilisez la ligne de
  commande OpenCode. OpenCode recharge sa configuration quand le fichier change ; redémarrez-le si Indica n'apparaît pas
  dans sa liste d'outils.
- Le `settings.json` de Zed contient des commentaires et son format pour les serveurs de contexte a changé en 2025, et la
  configuration de Continue est en YAML : Indica les affiche et ne les écrit jamais (`refused.print-only`).
- Sans `--yes`, `--install` et `--uninstall` demandent dans le terminal ; sans terminal, ils refusent (code 7,
  `consent.not-confirmed`). Rien à changer (déjà là, ou déjà retiré) ne demande rien et n’écrit rien.
- Claude Code compte comme présent quand `%USERPROFILE%\.claude\` ou `.claude.json` existe. Un fichier de configuration
  qui est un lien est refusé au lieu d’être remplacé. Chaque fichier garde ses clés dans leur ordre.
- Un client peut abandonner un outil avant la réponse du joueur : Codex CLI attend un outil 60 s par défaut. Ajoutez
  `tool_timeout_sec = 330` sous `[mcp_servers.indica]` si le joueur met plus de temps à répondre.
- Le chemin écrit est celui du `coroq-cli.exe` qui a tourné. Avec `C:\Program Files\Indica\coroq-cli.exe` :

`claude-desktop` :

```json
{
  "mcpServers": {
    "indica": {
      "args": [
        "mcp"
      ],
      "command": "C:\\Program Files\\Indica\\coroq-cli.exe"
    }
  }
}
```

`claude-code` :

```powershell
claude mcp add indica -- "C:\Program Files\Indica\coroq-cli.exe" mcp
```

`codex` :

```toml
[mcp_servers.indica]
command = "C:\\Program Files\\Indica\\coroq-cli.exe"
args = ["mcp"]
```

`generic` :

```json
{
  "args": [
    "mcp"
  ],
  "command": "C:\\Program Files\\Indica\\coroq-cli.exe",
  "name": "indica",
  "transport": "stdio"
}
```

`opencode` :

```json
{
  "mcp": {
    "servers": {
      "indica": {
        "type": "local",
        "command": [
          "C:\\Program Files\\Indica\\coroq-cli.exe",
          "mcp"
        ]
      }
    }
  }
}
```

Ou avec la ligne de commande OpenCode :

```powershell
opencode mcp add indica --global -- "C:\Program Files\Indica\coroq-cli.exe" mcp
```

## Ce que le joueur garde

Les garde-fous sont dans le lanceur, pas dans le client d’IA. La confirmation propre au client ne compte jamais.

- Activé par défaut, coupé avec l’interrupteur. Sans Autoriser les agents IA, toute tâche et toute lecture sont refusées
  (`agent_disabled`) ; seuls le schéma et la version répondent.
- **Ce que les agents peuvent faire**, famille par famille (Paramètres › Agents IA) : lectures ; changements de paramètres
  (les touches comprises) ; préparation des shaders (et vidage du cache) ; benchmarks ; lancement et arrêt du jeu ;
  sauvegardes ; mods ; captures montrées à l’agent. Tout est activé par défaut sauf les captures. Une famille coupée est
  refusée avant toute question (`permission_off`, code 6) : le dire au joueur et s’arrêter.
- **Lire sans demander à chaque fois** (activé par défaut). Coupé, chaque lecture interroge aussi le joueur.
- **Temps pour répondre** : 60, 120 (le défaut), 180 ou 300 s.
- Avant chaque tâche et chaque changement, Indica demande au joueur dans son propre dialogue : un benchmark, des
  shaders à préparer, le lancement du jeu, son arrêt, un changement ou une remise à zéro des paramètres, le conseil appliqué, une
  restauration des paramètres, un profil enregistré, remplacé ou supprimé, une copie des sauvegardes ou une
  restauration, un mod installé, activé ou désactivé, le cache de shaders vidé, les touches importées. Le dialogue montre le jeu,
  les paramètres changés, le profil et son contenu, la copie, le mod, les parties et les minutes, et que le jeu
  prend l’écran. Refuser est le choix par défaut. Sans réponse dans le temps choisi par le joueur, c’est un refus
  (`consent_timeout`, code 7). Ce qui se fait est ce que le dialogue a montré : ce qui a changé (ou est apparu) après la
  question est laissé tel quel (`consent_refused`).
- Une sauvegarde passe d’abord : les paramètres du jeu dans `agent\backups\`, les touches dans
  `agent\backups\controls\`, les sauvegardes de jeu sous forme de copie `beforeRestore`.
- Chaque opération est classée une seule fois, dans le lanceur : une lecture ne change aucune donnée du joueur (elle
  n’écrit que dans `agent\` : sa ligne de journal, la copie d’une capture), et un changement ne passe jamais par le
  chemin des lectures.
- Refus sans question : pour une tâche, le PC est sur batterie, un programme est en plein écran, la session Windows est
  verrouillée, le processeur est occupé à plus de 15 % ailleurs, ou une variable d’instrumentation lourde est définie
  dans l’environnement ; pour un changement, la session est verrouillée ou un programme est en plein écran (le joueur
  est en train de jouer : un agent arrête son propre jeu avec `job_stop`).
- Bornes d’une tâche : 24 parties et 90 minutes au plus, la partie jetable et les références comprises. Le joueur peut
  baisser les deux dans la page (jusqu’à 1 partie et 10 minutes). Dans le fichier de paramètres, `agentGames` et
  `agentMinutes` à 0 (jamais choisis) valent ce défaut, 24 parties et 90 minutes ; une valeur sous 10 minutes compte pour 10. Une partie dont la fin dépasserait les bornes ne
  démarre pas ; la tâche s’arrête à la borne même, la partie en cours terminée comme avec Échap.
- Pendant la tâche, un bandeau montre l’étape et les minutes restantes, et propose Arrêter. Ouvrir Indica demande s’il
  faut arrêter la tâche (Arrêter et ouvrir, Laisser finir). Un jeu lancé depuis Steam arrête la tâche
  (`player_wants_to_play`).
- Chaque commande d’agent est écrite dans `agent\audit.jsonl` : la commande, ses arguments en bref (noms d’options,
  identifiants, nombres, clés de paramètres et valeurs proposées ; tout autre mot devient `<text>`), la réponse au consentement, le
  code de sortie, la durée. La page montre les dernières sous **Ce qu’ils ont fait**.

> [!WARNING]
> Deux risques restent.
>
> - Un agent qui contrôle le bureau (un agent d’usage de l’ordinateur, par exemple) peut cliquer lui-même le dialogue de
>   consentement. Le dialogue protège contre un agent qui ne parle qu’au serveur MCP, pas contre celui qui pilote aussi
>   l’écran.
> - Avec **Voir les captures** activé, les captures que l’IA regarde partent chez son fournisseur.

## Outils

Chaque schéma d’entrée est fermé (`additionalProperties: false`). Le serveur vérifie chaque entrée contre sa
déclaration avant tout appel : clés connues, identifiants conformes à leur motif, nombres dans leurs bornes, mots de
leur liste. Une entrée invalide renvoie un résultat d’erreur de code 2 et n’exécute rien.

Nature : lecture, écriture (change les fichiers propres de l’agent ou les paramètres du jeu), tâche (lance une tâche
longue, voir plus bas). Consentement : le joueur est interrogé dans Indica.

| Outil | Ce qu’il fait | Nature | Consentement |
| --- | --- | --- | --- |
| `get_config` | Ce PC tel que le moteur en a besoin : cartes, processeur, mémoire, Windows, écrans, alimentation ; ce que le moteur a vu de chaque jeu. | lecture | non |
| `list_games` | La bibliothèque : numéro, titre, console, état des shaders. | lecture | non |
| `get_status` | Ce qui tourne et les shaders de chaque jeu, `prep_incomplete`, les écrans d’accueil passés. | lecture | non |
| `get_settings_reference` | Le catalogue des paramètres : clés, valeurs, défaut, contraintes. | lecture | non |
| `get_game_settings` | Les paramètres en vigueur d’un jeu, les valeurs refusées, ceux qu’une variable impose. | lecture | non |
| `validate_settings` | Vérifie des paramètres contre le catalogue et ses contraintes ; n’écrit rien dans le jeu. | lecture | non |
| `profile_save` | Enregistre un profil d’agent (`agent\profiles`, à part des préréglages du joueur). | écriture | oui |
| `profile_list` | Les profils de l’agent. | lecture | non |
| `profile_delete` | Supprime un profil de l’agent, jamais un préréglage du joueur. | écriture | oui |
| `profile_apply_to_game` | Écrit un profil dans les paramètres propres du jeu après une sauvegarde. | tâche | oui |
| `profile_restore_game` | Remet les paramètres d’avant le profil (dernière sauvegarde). | tâche | oui |
| `prep_start` | Prépare les shaders d’un jeu (`essential` ou `complete`). | tâche | oui |
| `bench_plan` | Le plan d’un benchmark sans le jouer : parties, combinaisons ignorées avec leur raison, minutes. Une combinaison que les paramètres de la base rendent impossible (`taa` à 0 avec DLSS, FSR ou XeSS) est ignorée avec une raison qui nomme la valeur de la base et le `set` qui permet de la mesurer. | lecture | non |
| `bench_start` | Lance un benchmark. | tâche | oui |
| `job_status` | L’état d’une tâche, son étape, son code et sa raison, avec ses derniers événements. | lecture | non |
| `job_wait` | Attend les prochains événements d’une tâche, 50 s au plus. | lecture | non |
| `job_stop` | Arrête la tâche en cours de cette session ; son jeu se termine comme avec Échap. | écriture | non |
| `list_results` | Les résultats des benchmarks, du plus récent au plus ancien, avec leurs marques et `zones` (chaque zone parcourue : `zone`, `fps`, `low1`, `over100`, `worst`). Les identifiants sont `run:<yyyyMMdd-HHmmss>[-<suffixe>]`, le suffixe jusqu’à 32 lettres minuscules et chiffres (les 32 chiffres hexadécimaux d’un passage lancé depuis la fenêtre). | lecture | non |
| `get_result` | Les résultats d’un passage, les paramètres appliqués, les marques, les pipelines et captures comptés. | lecture | non |
| `compare_results` | Deux passages comparés ; refusé s’ils ne sont pas comparables ; une différence seulement au-delà du bruit connu. | lecture | non |
| `get_frames` | Les temps par image d’un passage par tranches, les saccades, les fréquences ; images paginées avec `offset` et `limit`. Chaque liste compte 500 éléments au plus par défaut (`most`, de 10 à 3000) : tranches fusionnées en tranches plus larges (`step_ms` en donne la largeur), saccades, fréquences et sonde coupées, le nombre d’éléments laissés de côté dans `truncated`. | lecture | non |
| `list_shots` | Les captures d’un passage : nom, zone, heure, point. | lecture | non |
| `get_shot` | Une capture en image. | lecture | voir Images |
| `compare_shots` | Les captures de deux passages appariées, en images. | lecture | voir Images |
| `list_sessions` | Les parties mesurées (« Mesurer cette partie »). | lecture | non |
| `get_session` | Les chiffres d’une partie mesurée, par minute. | lecture | non |
| `get_live_stats` | Pendant qu’un jeu tourne : FPS affichés et rendus, temps par image, 1 % low, ce qui limite, VRAM utilisée et budget, compilation des shaders, chaîne d’upscaling (`coroq-cli live`). Sinon code 3 `game_not_running`. | lecture | non |
| `launch_game` | Lance un jeu pour le joueur (une tâche : suivez-la avec `job_wait` ; elle finit quand le jeu finit). `profile` facultatif. | tâche | oui |
| `stop_game` | Arrête le jeu en cours, comme Échap puis Quitter. | écriture | oui |
| `set_game_settings` | Change certains paramètres d’un jeu par les clés du catalogue (`settings: {key: value}`), après une sauvegarde. | écriture | oui |
| `reset_game_settings` | Remet les paramètres d’un jeu au conseil pour ce PC, après une sauvegarde. | écriture | oui |
| `get_recommendations` | Les paramètres conseillés pour ce PC, chaque changement avec sa raison (`from`, `to`, `reason`, `why`). | lecture | non |
| `apply_recommendations` | Écrit le conseil dans les paramètres du jeu, après une sauvegarde. | écriture | oui |
| `estimate_vram` | La mémoire vidéo que demandent les paramètres d’un jeu sur cette carte, avec `settings` essayés sur une copie. | lecture | non |
| `get_pc_checks` | Les vérifications de ce PC (ReBAR, vitesse mémoire, délai du pilote, disques, logiciels en conflit, Mode Jeu, plan et mode d’alimentation, fréquence d’écran, âge du pilote, Common Controls, VC++…), chacune avec sa correction. | lecture | non |
| `list_crashes` | Les rapports de plantage du moteur : cause, module fautif, résumé. | lecture | non |
| `get_crash` | Un rapport de plantage : cause, module fautif, exception, la correction connue, les lignes du rapport (masquées). | lecture | non |
| `get_logs` | La fin de `launcher.log` ou `engine.log` (`source`, `tail` jusqu’à 2000 lignes), masquée. | lecture | non |
| `list_saves` | Les instantanés des sauvegardes d’un jeu. | lecture | non |
| `snapshot_save` | Prend un instantané des sauvegardes. | écriture | oui |
| `restore_save` | Remet un instantané, après avoir gardé les sauvegardes actuelles comme instantané. | écriture | oui |
| `list_mods` | Les mods et les script hooks, et si chacun est activé. | lecture | non |
| `check_mod` | Lit un mod qui est sur ce PC, un `.dll`, un `.asi` ou un dossier extrait, sans le lancer : ce qu’il est, le chargeur qu’il lui faut, les bibliothèques qui manquent, où il va, les signes qu’il dessine par-dessus le jeu (`path`). | lecture | non |
| `install_mod` | Met ce mod à sa place et l’active. Avec `dry_run` à vrai (par défaut), il dit seulement ce qu’il ferait. Un autre fichier du même nom est laissé tel quel, sauf si `replace` est vrai. | écriture | oui, quand `dry_run` est faux |
| `get_mods_status` | Ce que la dernière partie a fait de chaque mod : chargé, ou refusé et pourquoi. | lecture | non |
| `set_mod_enabled` | Active ou désactive un mod (dès le prochain lancement). | écriture | oui |
| `shader_cache_status` | Les shaders de chaque jeu et la taille du cache. | lecture | non |
| `clear_shader_cache` | Vide le cache de shaders console d’un jeu : le prochain lancement prépare de nouveau. | écriture | oui |
| `get_bindings` | Les touches, par section (`keys`, `pad`, `mouse`…). | lecture | non |
| `set_bindings` | Écrit des touches dans chaque fichier de touches, après une sauvegarde (`bindings: {section: {action: "Key"}}`, 64 Ko au plus). | écriture | oui |
| `get_version` | La version du lanceur, son canal et la version du moteur. | lecture | non |
| `get_changelog` | Les notes hors ligne d’une version (`version` facultatif). | lecture | non |

> [!NOTE]
> - `send_preview` et `send_results` restent listés par le serveur et sont toujours refusés : tous deux renvoient une
>   erreur de code 2, sans `reason_id`. Les résultats restent sur ce PC.
> - `profile_save` (il peut remplacer un profil), `profile_delete`, `profile_apply_to_game`, `profile_restore_game` et
>   `job_stop`, comme chaque nouveau changement qui remplace ou retire quelque chose (les paramètres du jeu, les
>   sauvegardes, les touches, le cache, le jeu en cours), portent l’indication destructive. Un changement ou une lecture
>   attend la réponse du joueur : le serveur lui laisse 330 s (le plus long temps pour répondre, 300 s, et une marge)
>   avant d’abandonner.
> - Chaque outil a un `title`, les indications `readOnlyHint`, `destructiveHint`, `idempotentHint` et `openWorldHint`
>   (faux : rien ne sort du PC) et, sauf `get_shot` et `compare_shots` (images), un `outputSchema` pour son
>   `structuredContent`.
> - Une famille que le joueur a coupée répond code 6 avec `reason_id` `permission_off` : ne jamais réessayer.
> - `check_mod` et `install_mod` prennent un chemin complet de ce PC : il commence par une lettre de lecteur, ou par
>   `%USERPROFILE%`, `%APPDATA%` ou `%LOCALAPPDATA%`. Rien n’est téléchargé, aucune archive n’est ouverte, et rien du mod
>   n’est lancé.
> - `job_stop` déclare un `job_id` obligatoire. Le serveur exécute `stop --job` du lanceur : cette tâche seulement, et
>   seulement si cette session l’a lancée. `job_status` et `job_wait` ne lisent qu’une tâche de cette session (`not_found`
>   sinon).
> - Le serveur ne lit ni n’écrit aucun fichier : chaque réponse vient du lanceur, les paramètres passent par son entrée
>   standard, les captures arrivent dans la réponse. Chaque serveur a son propre jeton de session, joint à chaque commande.

## Tâches longues

Une tâche tourne dans le lanceur, pas dans le serveur : elle continue si le client se ferme, dans ses bornes.

1. `bench_start`, `prep_start`, `launch_game`, `profile_apply_to_game` ou `profile_restore_game` lance la commande du lanceur avec un
   identifiant de tâche (`job:<date>-<heure>-<hex>`) et attend au plus 45 s la réponse du joueur, l’effacement de la
   fenêtre et la première partie. Il rend `{job_id, state, plan, eta_s}` : `plan` donne le nombre de parties, les
   références, les combinaisons et les ignorées ; `eta_s` est la durée estimée en secondes.
2. État `asking` : le joueur n’a pas encore répondu. Il est refusé après le temps pour répondre du joueur (120 s par défaut).
   Suivez avec `job_wait`.
3. `job_wait` (`job_id`, `cursor`, `timeout_s` jusqu’à 50) rend les événements après le curseur, le curseur suivant et
   l’état. Rappelez-le avec le nouveau curseur jusqu’à ce que l’état soit `done`, `interrupted`, `failed` ou
   `refused`. Si le client donne un `progressToken`, le serveur envoie des `notifications/progress` pour chaque
   événement de partie ou de progression, et l’outil qui lance une tâche en envoie une pendant que le joueur est
   interrogé et une quand la tâche démarre.
4. `job_status` donne à tout moment l’état et les cinq derniers événements.
5. `job_stop` arrête la tâche de cette session en cours.
6. Un seul moteur sur la carte à la fois. Un second client qui lance une tâche pendant qu’une autre tourne reçoit le
   code 4 (`engine_running` ou `window_busy`).

Si le lanceur refuse au départ, le résultat d’erreur porte `job_id`, `code`, `reason_id` et `message`.

## Images

`get_shot` rend une capture en JPEG. Largeur : 1280 px par défaut, 1568 au plus, à partir de l’original de 1920 px.
`crop` est `[x, y, w, h]` en pixels de l’original.

`compare_shots` apparie les captures de deux passages par zone, heure et point, et rend deux paires par appel, soit 4
images au plus. `pair` est l’indice de la première paire à montrer (0 par défaut) ; rappelez avec un indice plus grand
pour les suivantes. Chaque image porte son passage, son nom, sa zone, son heure et son point.

Les deux outils ne marchent que si le joueur a activé **Voir les captures**. Sinon le résultat est le code 7,
`consent_refused`. Il en va de même pour la ressource des captures.

## Ressources et prompts

Ressources :

| URI | Contenu |
| --- | --- |
| `coroq://reference/settings.md` | Chaque paramètre, ses valeurs, quand il s’applique, ses contraintes. |
| `coroq://reference/variables.md` | Les variables du moteur qu’un agent peut régler : aucune dans cette version. |
| `coroq://reference/schema.json` | Les clés de chaque ligne JSON, les codes de sortie et d’erreur, les raisons, les contraintes. |
| `coroq://config` | Ce PC. |
| `coroq://runs` | Les résultats. |
| `coroq://runs/latest` | Les résultats du passage le plus récent. |
| `coroq://games` | La bibliothèque. |
| `coroq://live` | Les chiffres en direct du jeu en cours (`get_live_stats`). |
| `coroq://doctor` | Les vérifications de ce PC et leurs corrections (`get_pc_checks`). |
| `coroq://crashes` | Les rapports de plantage (`list_crashes`). |
| `coroq://logs/launcher` | Les 200 dernières lignes de `launcher.log`, masquées. |
| `coroq://logs/engine` | Les 200 dernières lignes de `engine.log`, masquées. |
| `coroq://version` | La version, le canal et la version du moteur. |

Modèles de ressources :

| Modèle d’URI | Contenu |
| --- | --- |
| `coroq://games/{n}/capabilities` | Ce que le moteur a vu d’un jeu. |
| `coroq://games/{n}/settings` | Les paramètres d’un jeu. |
| `coroq://games/{n}/recommendations` | Les paramètres conseillés pour ce PC, avec leurs raisons. |
| `coroq://games/{n}/vram` | La mémoire vidéo que demandent les paramètres du jeu. |
| `coroq://games/{n}/saves` | Les instantanés des sauvegardes du jeu. |
| `coroq://crashes/{id}` | Un rapport de plantage. |
| `coroq://runs/{id}/results` | Les résultats d’un passage. |
| `coroq://runs/{id}/frames.csv?offset={offset}&limit={limit}` | Les images d’un passage, pages de 5000 lignes au plus. |
| `coroq://runs/{id}/shots/{name}` | Une capture, avec la permission du joueur. |
| `coroq://sweeps/{id}` | Un balayage ou une matrice. |
| `coroq://jobs/{id}/log` | Les événements d’une tâche (NDJSON). |

Prompts :

| Prompt | Arguments | But |
| --- | --- | --- |
| `optimize_for_fps` | `game`, `target_fps` | Trouver les paramètres les plus beaux qui tiennent une cadence sur ce PC. |
| `compare_profiles` | `game`, `a`, `b` | Mesurer deux profils l’un contre l’autre, bruit mesuré. |
| `inspect_captures` | `a`, `b` | Comparer les captures de deux passages et dire ce qui change dans l’image. |
| `optimize_for_60` | `game` | Les paramètres pour 60 FPS sur ce PC : le conseil et la mémoire vidéo d’abord, puis la mesure. |
| `find_stutter` | `game` | Ce qui saccade et pourquoi : shaders, chiffres en direct, images des derniers passages, vérifications du PC, journaux. |
| `compare_runs` | `a`, `b` | Deux passages comparés : chiffres au-delà du bruit, images, captures. |
| `diagnose_crash` | `id` (facultatif) | La cause d’un plantage et sa correction, d’après le rapport, le journal du moteur et les vérifications du PC. |
| `check_this_pc` | aucun | Ce qu’il faut corriger sur ce PC, le plus important d’abord. |
| `install_a_mod` | `path` | Vérifier un mod qui est sur ce PC, montrer le plan, puis l’installer si le joueur est d’accord. |
| `port_a_mod` | `path` (facultatif) | Transformer en script hook un mod écrit pour un autre chargeur, à partir de ses sources. |

Règles que chaque prompt répète :

1. Lire `get_status` d’abord : le jeu doit être préparé (`prep_incomplete` faux) et avoir passé ses écrans d’accueil.
2. Planifier avec `bench_plan` avant `bench_start`, dans les bornes (24 parties et 90 minutes par défaut, 0 dans les
   paramètres du joueur valant ce défaut, ou celles, plus basses, du joueur).
3. La première partie d’une tâche est jetable, jamais mesurée. La garder.
4. Une différence ne compte qu’au-delà du bruit mesuré par les références. `unknown` avec la raison `drift` veut dire
   que le PC a changé pendant la tâche : ne pas conclure.
5. Ne jamais déclarer un paramètre sans effet avant d’avoir comparé ses captures avec `compare_shots`.
6. Le joueur est interrogé avant chaque tâche et chaque changement : attendre avec `job_wait`, ne jamais réessayer après
   un refus (code 7), et s’arrêter quand une famille est coupée (code 6, `permission_off`).

## Les mods avec une IA

Téléchargez vous-même le mod sur la page de son auteur, et extrayez-le dans un dossier à part. Fermez le jeu et la
fenêtre de Indica : tant que l’un des deux est ouvert, Indica n’installe rien. Tapez ensuite, avec le chemin de ce
dossier :

> Vérifie le mod qui est dans `C:\Mods\MonMod` avec Indica, dis-moi ce qui manque, puis installe-le si je suis d’accord.

L’IA lit les fichiers sans les lancer, dit quel chargeur ou quelle bibliothèque manque, et montre où irait chaque
fichier. Indica ouvre ensuite sa propre fenêtre pour vous demander votre accord : rien n’est copié avant que vous
choisissiez **Autoriser**. Après votre prochaine partie, demandez :

> Est-ce que mes mods se sont chargés dans Indica ? Sinon, pourquoi ?

`install_mod` refuse :

- une archive : extrayez-la d’abord ;
- un fichier du dossier d’un jeu, et un fichier qui porte le nom d’une des bibliothèques de Indica ;
- un lecteur réseau, un lien, et un chemin qui remonte avec `..` ;
- un fichier qui n’est pas une bibliothèque 64 bits, et un mod dont le chargeur n’est pas encore dans Indica ;
- un autre fichier du même nom, sauf si `replace` est vrai. L’ancien va alors avec les mods retirés.

Il ne change jamais un fichier du jeu : il n’écrit que dans le dossier des mods et dans les paramètres de Indica. Ce que
le mod fait une fois le jeu lancé dépend de son auteur : n’installez que ce qui vous inspire confiance. Pour les sortes
de mods, voir [Mods](mods.fr.md).

Nous ne l’avons encore essayé en jeu ni avec ViceHook ou ScriptHook, ni avec aucun mod.

### Le skill

Indica est livré avec un skill, `coroq-mods`, écrit en anglais : la méthode qu’une IA suit pour vérifier un mod,
l’installer, et transformer en script hook un mod écrit pour un autre chargeur, avec un exemple en C et en Rust. Un skill
est un dossier qui contient un `SKILL.md`. Copiez le dossier `docs\skills\coroq-mods`, qui est à côté de
`coroq-cli.exe`, dans le dossier des skills de votre client, puis relancez-le : la documentation du client nomme ce
dossier. À un client qui ne lit pas les skills, donnez le fichier lui-même. Les exemples ont été compilés et appelés hors
du jeu, jamais dedans.

## Erreurs

Un outil en échec renvoie `isError: true` et un résultat `{code, reason_id, error_code, message}`. Le code est le code
de sortie du lanceur ; `error_code` est le code textuel de l’erreur, `famille.motif`, par exemple `busy.engine-running`.
Un agent lit `reason_id` ou `error_code`, pas le message. Les vérifications propres du serveur renvoient le code 2,
`usage.bad-argument`, sans `reason_id`. `coroq-cli explain <code>` dit ce que signifie un code et comment réparer.

| Code | Famille | Sens |
| --- | --- | --- |
| 0 | | terminé |
| 1 | `failed` | échec ; le code d’erreur nomme ce qui a échoué |
| 2 | `usage` | arguments erronés, ou profil inconnu |
| 3 | `missing` | jeu, passage, capture ou profil introuvable |
| 4 | `busy` | occupé : un moteur tourne, la fenêtre est occupée, le joueur est en plein écran, ou le PC est occupé ailleurs |
| 5 | `stopped` | interrompu : arrêté, un lancement Steam, les bornes de la tâche |
| 6 | `refused` | refusé : ne peut pas tourner ici, agents coupés, non comparable |
| 7 | `consent` | consentement absent ou refusé : le dialogue du joueur, ou captures non autorisées |
| 8 | `quota` | quota atteint |

La liste des valeurs de `reason_id` est dans [cli.fr.md](cli.fr.md), section « Erreurs et raisons ». Les erreurs de protocole
utilisent les codes JSON-RPC : -32700 (erreur d’analyse), -32600 (requête invalide, lots), -32601 (méthode inconnue),
-32602 (outil inconnu ou paramètres invalides), -32603 (le lanceur n’a pas pu être exécuté), -32002 (ressource
introuvable), -32003 (capture refusée).

## Exemple de session

1. `get_status` avec `game: 1` : vérifier que les shaders sont `ready`, que `prep_incomplete` est faux et que les
   écrans d’accueil sont passés. Sinon `prep_start`, puis `job_wait`.
2. `bench_plan` avec `game: 1`, `factors: {"upscaler_mode": ["quality", "performance"]}`, `set: {"upscaler": "dlss"}`.
   Lire les parties, les combinaisons ignorées et les minutes.
3. `bench_start` avec les mêmes arguments. Il rend `{job_id, state: "asking", plan, eta_s}`. Le joueur répond dans
   Indica.
4. `job_wait` avec le `job_id` et `cursor: 0`. Répéter avec le `cursor` rendu jusqu’à ce que `state` soit `done`.
5. `list_results`, puis `get_result` pour l’identifiant de la matrice, et `compare_results` pour deux passages
   comparables. Ne croire une différence qu’au-delà du bruit.
6. `list_shots`, puis `compare_shots` avec les deux identifiants de passage. Si le joueur n’a pas autorisé les
   captures, le code 7 revient : le dire et s’arrêter.
