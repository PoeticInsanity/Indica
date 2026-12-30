# Fichiers de paramètres de Indica

`Docs / Lanceur / Fichiers de paramètres`

Où sont les fichiers de paramètres d'un jeu, comment le lanceur et le menu en jeu les partagent, et ce que veut dire chaque clé de `graphics.json`.

**Sur cette page :** [En bref](#en-bref) · [Apparence et accessibilité du lanceur](#apparence-et-accessibilité-du-lanceur) · [Sauvegardes et restauration des paramètres](#sauvegardes-et-restauration-des-paramètres) · [Où sont les fichiers](#où-sont-les-fichiers) · [Mode portable](#mode-portable) · [Un seul fichier pour le lanceur et F10](#un-seul-fichier-pour-le-lanceur-et-f10) · [Partager ou comparer des paramètres](#partager-ou-comparer-des-paramètres) · [Clés de `graphics.json`](#clés-de-graphics-json)

Pour les joueurs. Version anglaise : `settings.md`.

## En bref

- Chaque jeu garde ses paramètres dans son propre dossier. Les **Paramètres du jeu** du lanceur et le menu en jeu (F10) sont un seul menu, avec les mêmes pages, les mêmes noms et les mêmes valeurs : ils lisent et écrivent les mêmes fichiers, et un changement fait dans l'un apparaît dans l'autre.
- Pour comparer deux configurations, ou en porter une sur un autre PC, exportez un préréglage et importez-le là-bas.
- Indica ne modifie jamais les fichiers du jeu.

## Apparence et accessibilité du lanceur

**Paramètres › Général** contient les choix d’affichage et d’accessibilité propres au lanceur ; ils ne modifient pas les réglages graphiques d’un jeu :

| Paramètre | Choix | Effet |
| --- | --- | --- |
| **Langue d’affichage** | Système et les langues disponibles | Change la langue du lanceur et du menu en jeu (F10). |
| **Thème** | **Système**, **Sombre**, **Clair** | Suit Windows ou garde le lanceur sombre ou clair. |
| **Taille du texte** | **Petite**, **Moyenne**, **Grande** | Met à l’échelle le texte du lanceur ; il est réduit pour tenir dans la fenêtre au besoin. |
| **Réduire la transparence** | activé ou non | Utilise des panneaux opaques dans le lanceur et dans les panneaux du jeu (F9, F10). Activé par Windows quand la transparence est désactivée. |
| **Réduire les animations** | activé ou non | Réduit les transitions et animations. Activé par Windows quand les animations sont désactivées. |
| **Déplier toutes les sections** | activé ou non | Ouvre les sections des pages de paramètres du lanceur ; dans F10, s’applique au prochain lancement du jeu. |

## Sauvegardes et restauration des paramètres

**Paramètres › Général** › **Sauvegardes des réglages** conserve des copies de vos réglages du lanceur, touches, préréglages et choix de modules avant les changements, ainsi que les copies manuelles créées avec **Sauvegarder maintenant**. Les sauvegardes de jeu et les caches ne sont jamais inclus. Choisissez une sauvegarde puis **Revenir** pour la restaurer ; Indica enregistre d’abord vos réglages, touches, préréglages et choix de modules actuels pour que vous puissiez revenir en arrière à nouveau. La restauration remet les fichiers de la sauvegarde et laisse en place les fichiers ajoutés après elle ; en cas d’échec en cours de route, elle rétablit les fichiers déjà modifiés.

## Où sont les fichiers

| Quoi | Où |
| --- | --- |
| Graphismes, son et langue d'un jeu | `%APPDATA%\Indica\games\<clé>\graphics.json` |
| Panneau de performances et touches d'un jeu | `%APPDATA%\Indica\games\<clé>\overlay.toml` |
| Préréglages enregistrés | `%APPDATA%\Indica\presets\<nom>.json` |
| Fichiers du lanceur, point de départ d'un nouveau jeu | `%APPDATA%\Indica\graphics.json`, `%APPDATA%\Indica\overlay.toml` |

`<clé>` est un court code tiré du nom de l'exécutable du jeu ; cherchez le dossier modifié en dernier dans `%APPDATA%\Indica\games`.

> [!IMPORTANT]
> Les deux fichiers sont du texte : n'importe quel éditeur les ouvre, mais fermez d'abord le jeu et les paramètres du lanceur, sinon votre modification peut être écrasée.

## Mode portable

Indica peut garder ses fichiers dans son propre dossier, pour l'utiliser depuis un autre disque ou sur un autre PC : Paramètres › Shaders et stockage › **Mode portable** › **Activer…**. Il copie les paramètres, les sauvegardes, les shaders, les mods et les journaux de ce PC dans un dossier nommé `portable`, à côté de `Indica.exe`, puis redémarre. Les fichiers de ce PC restent où ils sont : supprimez-les vous-même si vous n'en avez plus besoin. Un script hook gardé hors du dossier des mods n'est pas copié : mettez-le d'abord dans ce dossier.

| Dans ces guides | En mode portable |
| --- | --- |
| `%APPDATA%\Indica` | `portable\Roaming\Indica` |
| `%LOCALAPPDATA%\Indica` | `portable\Local\Indica` |
| `Images\Indica` | `portable\Screenshots` |

- **Pour le déplacer**, fermez Indica, puis copiez son dossier entier. Il retrouve ses fichiers tout seul, et le jeu aussi s'il est au même endroit sur le disque de Indica. Les shaders sont préparés de nouveau sur un autre PC, et avec une carte NVIDIA dès que le dossier change.
- **Désactiver…** revient aux paramètres et aux sauvegardes de ce PC. Le dossier reste, renommé `portable-off`, et ses sauvegardes sont proposées sur la page du jeu, sous **Sauvegardes**.
- Pour démarrer sans rien de ce PC, créez vous-même un dossier vide nommé `portable` à côté de `Indica.exe`, puis ouvrez Indica.
- Indica doit être dans un dossier à vous, par exemple `C:\Jeux\Indica`, pas dans Program Files. Sur une clé USB, préférez exFAT ou NTFS : FAT32 refuse les fichiers de plus de 4 Go.
- Mettre à jour, réparer ou désinstaller Indica laisse le dossier `portable` en place. Les versions d'avant la 1.6.0 ne le connaissent pas : elles ouvrent les fichiers du PC.
- Ce que gardent Windows et le pilote graphique reste sur chaque PC : le profil et le cache de shaders du pilote, les raccourcis, les fichiers temporaires. Les captures déjà prises aussi.

## Un seul fichier pour le lanceur et F10

Le lanceur et le menu en jeu écrivent le même `graphics.json`. Chacun relit le fichier avant d'écrire et ne change que les clés que vous avez changées : ils ne s'annulent jamais l'un l'autre. Un paramètre marqué **Prochain lancement** ci-dessous est enregistré tout de suite et pris au prochain démarrage du jeu ; pendant une partie, le lanceur nomme ce qui l'attend et propose **Relancer le jeu**.

La ligne **Paramètres de jeu > Contrôles > Disposition des touches** du lanceur est un curseur à deux segments avec **Indica** (par défaut) et **Moderne**. **Indica** reprend les attributions clavier et souris d’origine **Jeu d’action** avec uniquement ces changements : `[keys] Walk = "LAlt"`, `DpadDown = "Down, Z"` (**Z** est une seconde touche de croix directionnelle bas pour la roue de la carte et des personnages, la flèche Bas d’origine restant en place, comme dans GTA V), `LS = "LShift, CapsLock"` et `RS = "C, CapsLock"` (**Verr. Maj** sur LS et RS forme le raccourci L3 + R3 pour la visée au ralenti et le scan à pied), `[on_foot] walk_scale = 0.4` (réglable de 20 % à 80 % dans F10), `[keys.vehicle] RB = "Mouse1, Q"` et `[keys.boat] RB = "Mouse1, Q"` (**Q** sélectionne la station suivante tandis que **Mouse1** reste), et `[mouse] enabled = true`. **Moderne** reprend les valeurs par défaut non modifiées de **Jeu d’action**. Choisir l’un ou l’autre l’applique aussitôt ; la ligne affiche **Personnalisée** quand l’overlay ne correspond à aucune des deux dispositions. Il n’y a ni aide Sprint, ni liaison `[keys] Sprint`, ni écriture de `on_foot.sprint_mode`, ni surcharge de A, X ou B, ni aucun autre changement. Une nouvelle installation utilise la disposition **Indica** par défaut sans écrire d’overlay ; les overlays des utilisateurs existants ne sont pas réécrits en silence. Appliquer une disposition écrit ses attributions dans tous les contextes (les valeurs d’origine **Jeu d’action** pour **Moderne**, ou **Jeu d’action** avec les changements ci-dessus pour **Indica**), supprime les anciens ajouts `[keys]` Sprint et Aérien, et laisse les icônes et les autres réglages sans rapport intacts. Les données des profils de raccourcis et les personnalisations sont conservées ; l’interface de profils par appareil n’est pas affichée dans ce suivi. F10 permet aussi de réassigner n’importe quelle touche. L’ancienne affectation RightStickMouse réservée à VODKA est absente et non prise en charge en 1.5.0 et a été retirée de cette référence.

## Partager ou comparer des paramètres

1. Ouvrez la page du jeu, puis **Paramètres du jeu**. **Préréglage** est la première ligne des **Paramètres rapides** : cliquez dessus pour ouvrir la liste.
2. Choisissez **Enregistrer ces paramètres sous…** pour garder ceux du moment, puis cliquez sur l'icône d'export à côté du nouveau préréglage.
3. Copiez le fichier `.json` sur l'autre PC. Là, ouvrez la même liste et choisissez **Importer…**.

Un préréglage contient le mode d'affichage, la résolution, la limite de FPS et les réglages graphiques de **Paramètres rapides** et **Graphismes** ; ce qu'il ne nomme pas revient à son défaut. Le reste ne change pas sur ce PC : écran, touches, panneau de performances, son, langue et limite de VRAM. Les préréglages fournis **Series S**, **Series X** et **PS5 Pro** choisissent aussi leur Console ; vos propres préréglages ne changent jamais la console. Pour comparer 1:1 avec un autre build, exportez un préréglage des deux côtés et comparez les deux fichiers dans un éditeur de texte : chaque ligne est une clé des tableaux ci-dessous.

Le préréglage en cours est coché dans la liste. Changez un paramètre qu'il contient et la ligne indique **Personnalisé**, avec le préréglage de départ et le nombre de paramètres modifiés : **Rétablir** revient à ce préréglage, **Enregistrer** garde votre mélange sous un nom. Juste après un choix, **Annuler** remet ce qu'il y avait avant. Si vous choisissez un préréglage alors que la ligne indique **Personnalisé**, ces paramètres restent dans la liste sous **Personnalisé**, *comme avant* : choisissez-les et ils reviennent tous. Les icônes à côté de vos préréglages les renomment, les exportent et les suppriment. Chaque jeu a son propre préréglage en cours, écrit sous la clé `preset` de son `graphics.json` ; les paramètres d'avant sont sous `custom`.

Un fichier importé doit être un préréglage Indica de 64 Ko au plus, en JSON simple. Un paramètre inconnu ou donné deux fois, l'écran, le périphérique audio, la langue ou la console de ce PC, ou une valeur que le jeu refuse arrêtent l'import avant toute écriture ; remplacer un préréglage du même nom demande d'abord.

## Clés de `graphics.json`

Les clés écrites `groupe.nom` sont dans l'objet `groupe` (`display`, `audio`). Une clé absente prend son défaut. **Mémorisé** veut dire que le lanceur garde la valeur pour le générateur d'image (mise à l'échelle) auquel elle appartient.

### Graphismes

| Clé | Paramètre | Valeurs | Défaut | Prise en compte |
| --- | --- | --- | --- | --- |
| `upscaler` | Mise à l’échelle | `off`, `dlss`, `fsr`, `xess` | `auto` | En direct |
| `fsr_version` | Version de FSR | `auto`, `4`, `4-light`, `3.1` | `auto` | Prochain lancement |
| `dlss_mode` | Mode de mise à l’échelle | `dlaa`, `quality`, `balanced`, `performance`, `ultra_performance`, `custom` | Celui conseillé pour la carte, `quality` sans conseil | En direct |
| `render_scale` | Résolution interne | 33 – 100 | `75` | En direct |
| `sharpen` | Netteté | 0 – 1 (pas 0.1) | `0` | En direct |
| `sharpen_dlss` | Netteté | 0 – 1 (pas 0.1) ou `null` | — | Mémorisé |
| `sharpen_fsr` | Netteté | 0 – 1 (pas 0.1) ou `null` | — | Mémorisé |
| `sharpen_xess` | Netteté | 0 – 1 (pas 0.1) ou `null` | — | Mémorisé |
| `dlss_sharpener` | Netteté | `nis`, `cas`, `rcas` | `nis` | En direct |
| `fsr_sharpener` | Netteté | `rcas`, `nis` | `rcas` | Prochain lancement |
| `frame_rate_cap` | Limite de FPS | `0`, `20`, `30`, `40`, `60`, `75`, `80`, `90`, `120`, `144` | `0` | En direct |
| `middle_image` | Indica Flow | `auto`, `on`, `off` | `auto` | En direct ; prochain lancement pour l'activer si le jeu a démarré sans |
| `middle_image_steps` | Minimum d'images du jeu | `24`, `20`, `30`, `35`, `40` | `24` | En direct |
| `frame_generation` | Génération d’images | `off`, `2x`, `3x`, `4x`, `5x`, `6x`, `8x`, `dynamic` | `off` | En direct |
| `frame_generation_multiplier` | Génération d’images | `2`, `3`, `4`, `5`, `6`, `8` | `2` | En direct |
| `frame_generator` | Générateur d’images | `dlss`, `fsr`, `xess` | `auto` | En direct |
| `frame_generation_auto` | Génération automatique | `true`, `false` ou `null` | `false` | En direct |
| `frame_rate_cap_frames` | La limite porte sur | `displayed`, `rendered` ou `null` | `displayed` | En direct |
| `reflex` | NVIDIA Reflex | `off`, `on`, `boost` | `on` | En direct |
| `anti_lag` | AMD Anti-Lag 2 | `true`, `false` | `true` | En direct |
| `vendor_latency` | AMD Anti-Lag 2, Intel XeLL | `true`, `false` | `false` | Prochain lancement |
| `ray_tracing_mode` | Ray tracing | `dxr`, `off` ou `null` | `dxr` | Prochain lancement |
| `dlss_rr` | DLSS Ray Reconstruction | `true`, `false` ou `null` | `false` | En direct |
| `fsr_rr` | AMD FSR Ray Regeneration | `true`, `false` ou `null` | `false` | En direct |
| `rt_off_light` | Éclairage de repli sans RT | `uniform`, `off` | `uniform` | Prochain lancement |
| `texture_detail` | Détail des textures | `0`, `1`, `2` | `0` | En direct |
| `anisotropic_filtering` | Filtrage anisotrope | `auto`, `2`, `4`, `8`, `16` | `auto` | En direct |
| `texture_sharpness` | Netteté des textures | `off`, `soft`, `sharp` | `sharp` | En direct |
| `draw_distance` | Distance d’affichage | `50`, `60`, `70`, `80`, `90`, `100`, `125`, `150`, `175`, `200` ou `null` | `100` | En direct |
| `crowd_density` | Densité de la foule | `20`, `30`, `40`, `50`, `60`, `70`, `80`, `90`, `100` ou `null` | `100` | En direct |
| `traffic_density` | Densité du trafic | `20`, `30`, `40`, `50`, `60`, `70`, `80`, `90`, `100` ou `null` | `100` | En direct |
| `rain_fix` | Pluie hors mission | `true`, `false` | `true` | En direct |
| `dlss_preset` | Modèle DLSS | `default`, `recommended`, `j`, `k`, `l`, `m` | `default` | Prochain lancement |
| `dlss_int8` | DLSS allégé | `off`, `precision`, `performance` | `off` | En direct |
| `render_grid` | Taille de rendu sur une grille de 16 pixels | `on`, `off` | `on` | Prochain lancement |
| `dlss_nr` | DLSS 5 (expérimental) | `off`, `auto`, `on` | `off` | En direct |
| `dlss_nr_scale` | Résolution de DLSS 5 | `100`, `75`, `50`, `25` | `100` | En direct |
| `dlss_nr_passes` | Passes de DLSS 5 | `1`, `2`, `3` | `1` | En direct |
| `dlss_nr_strength` | Force de DLSS 5 | `100`, `80`, `60`, `40`, `20` | `100` | En direct |
| `dlss_nr_style` | Style de DLSS 5 | `1`, `0`, `2` | `1` | En direct |
| `dlss_nr_detail` | Détail local de DLSS 5 | `default`, `0`, `10`, `25`, `50`, `75`, `100`, `150`, `200` | `default` | En direct |
| `dlss_nr_tone` | Tonalité locale de DLSS 5 | `default`, `0`, `10`, `25`, `50`, `75`, `100`, `150`, `200` | `default` | En direct |
| `dlss_nr_faces` | Visages avec DLSS 5 | `default`, `0`, `10`, `25`, `50`, `75`, `100`, `150`, `200` | `default` | En direct |
| `dlss_nr_intensity` | Intensité du modèle DLSS 5 | `default`, `0`, `10`, `25`, `50`, `75`, `100`, `150`, `200` | `default` | En direct |
| `dlss_nr_preset` | Préréglage du modèle DLSS 5 | `auto`, `a`, `b` | `auto` | En direct |
| `dlss_nr_auto_mask` | Masque automatique de DLSS 5 | `on`, `off` | `on` | En direct |
| `menu_fg_pause` | Pause dans les menus du jeu | `on`, `off` | `on` | Prochain lancement |
| `frame_warp` | Frame Warp (expérimental) | `true`, `false` | `false` | En direct |
| `frame_warp_reach` | Rotation maximale | `10`, `15`, `19`, `25`, `30`, `40` | `19` | En direct |
| `frame_warp_edges` | Bords | `mirror`, `stretch` | `mirror` | En direct |
| `mfg_unlocker` | Débloquer la génération multiple (non officiel) | `true`, `false` ou `null` ; sur RTX 40, `true` charge MFG Unlocker à chaque lancement, quel que soit `frame_generation`. Un `graphics.json` qui contient `3x` à `6x` sans cette clé est lu comme `true` ; un préréglage sans elle laisse le réglage tel quel | `false` | Prochain lancement |
| `dlss_fg_rtx2030` | Génération d’images DLSS (non officielle) | `true`, `false` ou `null` | `true` | Prochain lancement |
| `mfg_unlocker_version` | Version de MFG Unlocker (non officiel) | `auto`, `1.7.3`, `1.8.1`, `own` (votre fichier, choisi dans le lanceur) ; sur RTX 50, `1.7.3` et `1.8.1` ne chargent rien | `auto` | Prochain lancement |
| `xefg_mfg` | XeSS FG ×3 et ×4 (non officiel) | `true`, `false` ou `null` | `false` | Prochain lancement |
| `fg_motion_repair` | Réparation du mouvement | `on`, `off` | `on` | Prochain lancement |
| `rr_raw_shadows` | Ombres sous Ray Reconstruction | `off`, `sun`, `both` | `off` | Prochain lancement |
| `rt_hold_frames` | Attente après un chargement | `auto`, `off` | `auto` | Prochain lancement |
| `rt_tuning` | Ajustement du débruitage RT | `off`, `auto`, `crisp`, `max`, `raw` | `off` | Prochain lancement |
| `gi_ultra` | Éclairage global Ultra | `off`, `on` | `off` | Prochain lancement |
| `gi_hold` | Lumière indirecte plus stable | `off`, `on` | `off` | Prochain lancement |
| `full_reflections` | Reflets en pleine résolution | `off`, `on` | `off` | Prochain lancement |
| `rr_reflections` | Reflets de la Ray Reconstruction | `title`, `strip`, `raw`, `sharp` | `title` | Prochain lancement |
| `rr_grain_filter` | Filtre de grain des reflets | `off`, `on` | `off` | En direct |
| `sun_shadow_full` | Carte d’ombre du soleil entière | `off`, `on` | `off` | Prochain lancement |
| `rr_model` | Modèle de Ray Reconstruction | `auto`, `d`, `e`, `f`, `default` | `auto` | Prochain lancement |
| `rt_compact_prebuilt` | Compacter les structures préconstruites | `auto`, `on`, `off` | `auto` | Prochain lancement |
| `rt_experimental` | Améliorations RT expérimentales | `off`, `on` | `off` | Prochain lancement |
| `rt_probes` | Espacement des sondes GI Ultra | `32`, `16`, `8` | `32` | Prochain lancement |
| `hair_shadows` | Cheveux dans les ombres du soleil | `on`, `off` | `on` | Prochain lancement |
| `tree_distance` | Distance des arbres | `100%`, `150%`, `200%`, `300%`, `400%` | `100%` | Prochain lancement |
| `async_compute_queue` | File de calcul asynchrone | `off`, `on` | `off` | Prochain lancement |
| `background_frame_cap` | Limite de FPS en arrière-plan | `0`, `30`, `60` | `0` | En direct |
| `frame_rate_vrr` | Limite de FPS pour le VRR | `true`, `false` | `false` | En direct |
| `frame_latency` | Limite d’images en file d’attente | `off`, `1`, `2` | `off` | Prochain lancement |
| `vram_limit_mb` | Limite de VRAM | 2048 – 2147483647 | `0` | Prochain lancement |
| `alias_share` | Mémoire partagée des surfaces | `auto`, `on`, `off` | `auto` | Prochain lancement |
| `texture_budget` | Budget de textures | `game`, `reduced`, `auto` | `game` | Prochain lancement |
| `zlib_cache_mb` | Cache des données décodées | `auto`, `off`, `256`, `512`, `1024` | `auto` | Prochain lancement |
| `driver_cache_trim` | Allègement du cache de shaders du pilote | `auto`, `off` | `auto` | Prochain lancement |
| `shared_pressure` | Pression sur la mémoire partagée (expérimental) | `on`, `off` | `on` | Prochain lancement |
| `world_targets_room` | Place pour l’entrée dans le monde (expérimental) | `on`, `off` | `on` | Prochain lancement |
| `copy_heap_mib` | Taille des heaps de copie | `auto`, `4`, `8`, `16` | `auto` | Prochain lancement |
| `stream_pool_12g` | Grande réserve de streaming | `on`, `off` | `on` | Prochain lancement |
| `resizable_bar` | Resizable BAR | `on`, `off` | `on` | Prochain lancement |
| `dlss_keep_sr` | Garder la mise à l’échelle DLSS chargée | `auto`, `on`, `off` | `auto` | Prochain lancement |

### Affichage

| Clé | Paramètre | Valeurs | Défaut | Prise en compte |
| --- | --- | --- | --- | --- |
| `display.mode` | Mode d’affichage | `borderless`, `fullscreen`, `windowed` | `borderless` | En direct |
| `display.lines` | Résolution | 720 – 2160 ou `null` | absent | Prochain lancement |
| `display.width` | Résolution | 320 – 16384 ou `null` | absent | Prochain lancement |
| `display.height` | Résolution | 320 – 16384 ou `null` | absent | Prochain lancement |
| `display.refresh` | Résolution | 1 – 1000 ou `null` | absent | Prochain lancement |
| `display.shape` | Format d’image | `16:9`, `screen`, `16:10`, `21:9`, `32:9` | `screen` | Prochain lancement |
| `display.aspect` | Ajustement de l’image | `wide`, `pillarbox`, `stretch`, `screen` | `screen` | En direct |
| `display.wide_ui` | Interface ultra-large | `edges`, `centered` ou `null` | absent | Prochain lancement |
| `display.tearing` | Autoriser le tearing | `true`, `false` | `true` | Prochain lancement |
| `display.monitor` | Écran | texte ou `null` | absent | Prochain lancement |
| `display.monitor_id` | Écran | texte ou `null` | absent | Prochain lancement |
| `display.color_filter` | Filtre de couleur | `0`, `25`, `50`, `75`, `100` | `0` | En direct |
| `display.hdr` | HDR | `auto`, `on`, `off` | `off` | Prochain lancement |
| `display.hdr_look` | Rendu HDR | `original`, `soft`, `contrast` | `original` | En direct |
| `display.hdr_peak` | Pic de luminosité | `0`, `400`, `600`, `800`, `1000`, `1500`, `2000`, `4000` | `0` | Prochain lancement |
| `display.hdr_paper_white` | Luminosité de l’interface | `80`, `100`, `120`, `150`, `180`, `200`, `250`, `300`, `400`, `500` | `200` | En direct |
| `display.hdr_black` | Niveau de noir | `0`, `1`, `10`, `50`, `100`, `500`, `1000` | `0` | Prochain lancement |
| `dolby_vision` | Dolby Vision | `auto`, `on`, `off` | `auto` | Prochain lancement |
| `dolby_vision_hold` | Maintien Dolby Vision (expérimental) | `off`, `on` | `off` | Prochain lancement |
| `hdr_refresh` | Rafraîchissement HDR au démarrage | `on`, `off` | `on` | Prochain lancement |
| `first_person` | Vue à la première personne | `true`, `false` | `false` | En direct |
| `first_person_fov` | Champ de vision à la première personne | `0`, `70`, `75`, `80`, `85`, `90`, `95`, `100`, `105`, `110`, `115`, `120` | `0` | En direct |
| `fov_on_foot` | Champ de vision à pied | `0`, `85`, `90`, `95`, `100`, `105`, `110`, `115`, `120` | `0` | En direct |
| `fov_vehicle` | Champ de vision en véhicule | `0`, `85`, `90`, `95`, `100`, `105`, `110`, `115`, `120` | `0` | En direct |
| `vignette` | Vignettage | `true`, `false` ou `null` | `true` | En direct |
| `depth_of_field` | Profondeur de champ | `true`, `false` ou `null` | `true` | En direct |
| `heat_haze` | Brume de chaleur | `true`, `false` ou `null` | `true` | En direct |
| `dark_edges` | Bords d’écran assombris | `true`, `false` ou `null` | `true` | En direct |
| `aim_vignette` | Vignettage à la visée | `true`, `false` ou `null` | `true` | En direct |
| `speed_vignette` | Vignettage de vitesse | `true`, `false` ou `null` | `true` | En direct |
| `film_grain` | Grain de film | `true`, `false` ou `null` | `true` | En direct |
| `lens_flares` | Reflets d’objectif | `true`, `false` ou `null` | `true` | En direct |
| `cutscene_bars` | Bandes noires des cinématiques | `on`, `off` | `on` | Prochain lancement |

### Commandes

| Clé | Paramètre | Valeurs | Défaut | Prise en compte |
| --- | --- | --- | --- | --- |
| `camera_turn` | Vitesse de rotation de la caméra | `all`, `mouse`, `title` | `all` | Prochain lancement |
| `truekeys` | Clavier et souris gérés par, quand TrueKeys est dans le dossier du jeu | `truekeys` ou Indica | `truekeys` | Prochain lancement |
| `mouse_raw_reclaim` | Récupérer la souris après un overlay | `on`, `off` | `on` | Prochain lancement |
| `vehicle_right_click` | Clic droit libre en véhicule | `on`, `off` | `on` | Prochain lancement |
| `ps5_feel` | Retour haptique PS5 (expérimental) | `off`, `auto`, `on` | `off` | Prochain lancement |
| `xbox_light` | Lumière du bouton Xbox | `on`, `off` | `on` | Prochain lancement |
| `rumble_glow` | Lueur des vibrations | `on`, `off` | `on` | Prochain lancement |
| `player_light` | Voyant du joueur | `on`, `off` | `on` | Prochain lancement |

### Son

| Clé | Paramètre | Valeurs | Défaut | Prise en compte |
| --- | --- | --- | --- | --- |
| `audio.device` | Sortie audio | texte ou `null` | `default` | En direct |
| `audio.device_name` | Sortie audio | texte ou `null` | absent | En direct |
| `audio.volume` | Volume | 0 – 100 ou `null` | absent | En direct |
| `audio.mute_unfocused` | Couper le son en arrière-plan | `true`, `false` | `false` | En direct |
| `audio.channels` | Haut-parleurs | `auto`, `stereo`, `5.1`, `7.1` | `auto` | En direct |
| `audio.latency` | Latence audio | `auto`, `low`, `safe` | `auto` | En direct |
| `audio_cores` | Cœurs audio | `fast`, `primary`, `all` | `fast` | Prochain lancement |
| `audio_realtime` | Audio en temps réel | `off`, `on` | `off` | Prochain lancement |

### Système

| Clé | Paramètre | Valeurs | Défaut | Prise en compte |
| --- | --- | --- | --- | --- |
| `language` | Langue | `system`, `en`, `fr`, `es`, `de`, `it`, `pt-BR`, `ru`, `pl`, `zh-CN` | `en` | En direct |
| `console_request` | Console | `series-x`, `series-s` ou `null` | absent | Prochain lancement |
| `skip_intro` | Passer les vidéos d’intro | `on`, `off` | `on` | Prochain lancement |
| `process_priority` | Priorité du jeu | `normal`, `above_normal` | `normal` | En direct |
| `cpu_placement` | Cœurs du processeur | `fast`, `title`, `free`, `auto`, `no-lpe` | `fast` | Prochain lancement |
| `efficient_cores` | Cœurs efficients (E-cores) | `pipelines`, `all`, `off` | `pipelines` | Prochain lancement |
| `ccd_placement` | Répartition sur les CCD | `ccd`, `split`, `off` | `ccd` | Prochain lancement |
| `pipeline_workers` | Threads de compilation des shaders | `0`, `1`, `2`, `4` | `0` | Prochain lancement |
| `keep_awake` | Garder l’écran allumé | `true`, `false` | `true` | Prochain lancement |
| `indirect_guard` | Protection des draw calls indirects | `off`, `on` | `off` | Prochain lancement |
| `amd_glass_prepass` | Prépasse du verre cassable | `auto`, `on`, `off` | `auto` | Prochain lancement |
| `recording_threads` | Threads de rendu | `auto`, `5`, `6`, `7`, `8` | `auto` | Prochain lancement |
| `weather_fix` | Correctif de la météo | `on`, `off` | `on` | Prochain lancement |
| `storm_rain` | Pluie d’orage | `on`, `off` | `on` | Prochain lancement |
| `window_lights_fix` | Correctif des fenêtres éclairées au loin | `on`, `off` | `on` | Prochain lancement |
| `water_order` | Remous d’eau stables | `on`, `off` | `on` | Prochain lancement |
| `trees_after_world` | Paramètres des arbres après le chargement du monde | `on`, `off` | `on` | Prochain lancement |
| `lod_yield` | Réduire la distance si le streaming est saturé | `on`, `off` | `on` | Prochain lancement |
| `fg_motion_blur` | Flou de mouvement avec la génération d’images | `on`, `off` | `on` | Prochain lancement |
| `save_background` | Sauvegarde en arrière-plan | `on`, `off` | `on` | Prochain lancement |
| `xma_lead_wait` | Mise en veille des décodeurs audio | `on`, `off` | `on` | Prochain lancement |
| `file_cache` | Cache de fichiers Windows | `on`, `off` | `on` | Prochain lancement |
| `zlib_decoder` | Décodeur zlib | `libdeflate`, `zlib-rs` | `libdeflate` | Prochain lancement |
| `pool_loan` | Mémoire de streaming en plus | `on`, `off` | `on` | Prochain lancement |
| `amd_wave32` | Calcul en Wave32 (expérimental) | `on`, `off` | `on` | Prochain lancement |
| `barrier_merge` | Fusion des barrières | `on`, `off` | `on` | Prochain lancement |
| `barrier_skip_reads` | Ignorer les barrières lecture vers lecture | `on`, `off` | `on` | Prochain lancement |
| `transition_runs` | Regrouper les transitions voisines | `on`, `off` | `on` | Prochain lancement |
| `coalesce_list_barriers` | Grouper les appels de barrières | `on`, `off` | `on` | Prochain lancement |
| `queue_layer_barriers` | Grouper les attentes du moteur | `on`, `off` | `on` | Prochain lancement |
| `coalesce_mixed_barriers` | Grouper les barrières mixtes (expérimental) | `on`, `off` | `on` | Prochain lancement |
