# Profil NVIDIA et Réparer

`Docs / Lanceur / Profil NVIDIA et Réparer`

Savoir ce que le profil du pilote NVIDIA règle pour le moteur, comment il reste en place, et ce que fait Réparer.

**Sur cette page :** [Le profil](#le-profil) · [Avant chaque partie](#avant-chaque-partie) · [Le moteur dans un autre profil](#le-moteur-dans-un-autre-profil) · [Réparer](#réparer) · [Le fichier du cache de shaders du pilote](#le-fichier-du-cache-de-shaders-du-pilote) · [Sans carte NVIDIA](#sans-carte-nvidia)

## Le profil

Avec une carte NVIDIA, le lanceur donne au moteur son propre profil dans les paramètres du pilote NVIDIA, nommé **Indica**. Paramètres › Ce PC le montre sous **Pilote NVIDIA**. L'outil qui l'écrit, `coroq-nvprofile.exe`, est à côté du lanceur.

Le profil contient `coroq-engine.exe` et les exécutables des jeux de votre bibliothèque, et seulement les paramètres mesurés pour le moteur :

| Paramètre | Valeur | Pourquoi |
| --- | --- | --- |
| Espace d'adresses du tas de shaders | 2 Go (Automatique, 1 Go si la VRAM de la carte n'est pas connue ; 1 ou 2 Go au choix), au lieu des 512 Mo par défaut du pilote en DirectX 12 | plus de place pour les shaders, ceux du ray tracing compris |
| Taille du cache de shaders du pilote | 10 Go | le pilote ouvre tout son cache de shaders à chaque démarrage ; un cache plus petit garde cette mémoire basse, et les pipelines du moteur lui laissent peu à compiler |
| Resizable BAR | activé, jusqu'à 1 Go, si le PC l'a activé et si le paramètre **Resizable BAR** n'est pas coupé | le moteur écrit directement dans la VRAM |

> [!NOTE]
> Changer les paramètres du pilote demande les droits d'administrateur : Windows peut les demander une fois. Les profils propres à NVIDIA ne sont jamais modifiés, et un paramètre que vous ajoutez vous-même au profil Indica reste quand le lanceur le réapplique.

| Commande | Ce qu'elle fait | Par défaut |
| --- | --- | --- |
| **Tenir le profil NVIDIA à jour** | Activé : le profil est appliqué, et vérifié avant chaque partie. Désactivé : il est retiré du pilote, dont les propres paramètres s'appliquent. | Activé |
| **Appliquer maintenant** | Applique le profil tout de suite. Affiché tant qu'il n'est pas en place. | — |
| **Espace d'adresses des shaders** | Automatique, 1 Go ou 2 Go : le premier paramètre ci-dessus. | Automatique |
| **Cache des shaders du pilote : 10 Go** | Porte à 10 Go la taille du cache propre au pilote, commune à tous les programmes, quand elle est plus petite ; ne la baisse jamais. Désactivé : la taille d'avant revient. | Activé |
| **Réparer les paramètres NVIDIA** | Voir [Réparer](#réparer) plus bas. Grisé pendant une partie. | — |

La ligne sous l'interrupteur donne l'état :

- **Seulement les paramètres mesurés pour le moteur**, puis leur liste : le profil est en place.
- **Appliqué avant le lancement du prochain jeu**
- **Absent ou modifié dans le pilote**
- **Windows n'a pas donné les droits administrateur : le profil n'est pas appliqué. Appliquez-le d'ici quand vous voulez.**
- **Désactivé : les paramètres du pilote s'appliquent**
- **Le moteur est dans le profil NVIDIA « … » : les paramètres de Indica ne s'y appliquent pas**

## Avant chaque partie

Le pilote peut perdre le profil sans que le lanceur le voie : une installation propre du pilote, des paramètres NVIDIA remis à zéro ou importés. Tant que **Tenir le profil NVIDIA à jour** est activé, le lanceur relit donc le pilote avant chaque partie (en lecture seule) et vérifie trois choses : le profil est là, le moteur y est, chaque paramètre a sa valeur.

- Quelque chose d'absent ou de modifié, ou les jeux de la bibliothèque changés depuis la dernière fois : le profil est réappliqué avant la partie. S'il avait été perdu ou modifié, le lanceur le dit.
- Droits d'administrateur refusés auparavant : le lanceur ne redemande pas, et le dit en une ligne : **Profil NVIDIA de Indica absent ou modifié : Paramètres › Ce PC › Réparer les paramètres NVIDIA**
- Aucun pilote NVIDIA ne répond : rien n'est vérifié.

La partie démarre dans tous les cas. Ce que la vérification a trouvé va dans `launcher.log`, et les rapports de plantage portent l'état du profil.

## Le moteur dans un autre profil

Un autre outil peut ranger `coroq-engine.exe` dans un profil à lui. Les paramètres de Indica n'atteignent alors plus le moteur. Avant une partie, une fois par démarrage du lanceur, celui-ci demande **Remettre le moteur dans le profil de Indica ?** : *Il est rangé dans le profil NVIDIA « … », où les paramètres de Indica ne s'appliquent pas*.

- **Remettre** range le moteur dans le profil Indica, puis la partie démarre.
- **Laisser** ne change rien, et la partie démarre.

Le moteur n'est jamais déplacé sans votre accord. Les rapports de plantage ne portent jamais le nom de l'autre profil.

## Réparer

Paramètres › Ce PC › **Réparer les paramètres NVIDIA**. **Réparer** suit ces étapes, puis résume ce qu'il a fait :

1. **Le profil** est réappliqué, tant que **Tenir le profil NVIDIA à jour** est activé. Désactivé, il est laissé tel quel.
2. **Les caches du pilote** du moteur trop gros pour ce PC sont supprimés. Le pilote en recrée.
3. **Les anciennes installations** : le lanceur cherche dans `%LOCALAPPDATA%`, `%APPDATA%` et `%LOCALAPPDATA%\Programs` ce qu'ont laissé des installations précédentes : le dossier d'un moteur, son cache, son dossier de données. Elles sont reconnues à leur contenu, jamais à un nom. S'il en trouve, il demande **Retirer les anciennes installations ?** : *Dossiers : 2 (3,1 Go). Les sauvegardes restent en place.* **Retirer** ou **Garder**.
4. **Le moteur dans un autre profil** : **Remettre le moteur dans le profil de Indica ?**, comme plus haut.

Le résumé tient en une notification : **Profil NVIDIA réappliqué.** ou **Profil NVIDIA déjà en place.**, puis **Caches du pilote vidés : 1.**, **Anciennes installations retirées : 2 (3,1 Go).**, **Sauvegardes laissées en place.**, ou **Rien à réparer.**

> [!IMPORTANT]
> Réparer ne touche jamais une sauvegarde. Chaque dossier `saves` et `storage`, et chaque copie des sauvegardes faite avant un déplacement de dossier, reste en place, avec les dossiers qui le contiennent.

Jamais pris pour une ancienne installation : les dossiers actuels de Indica, les dossiers de Kelvaroq dont Indica importe les données, les dossiers choisis dans Paramètres › Shaders et stockage, le dossier du lanceur, ceux des jeux et le dossier temporaire de Windows. Rien n'est retiré pendant qu'un moteur tourne (**Anciennes installations non retirées : un moteur tourne.**). Chaque dossier est revérifié juste avant son retrait, et un fichier occupé reste (**Retrait incomplet, fichiers occupés : 1.**).

## Le fichier du cache de shaders du pilote

Le pilote NVIDIA garde les shaders compilés du moteur dans un fichier de `%LOCALAPPDATA%\NVIDIA\DXCache` et le projette en entier en mémoire à chaque démarrage. Les 10 Go du profil ne réduisent pas un fichier déjà là. Après chaque partie ou préparation des shaders, quand aucun moteur ne tourne, le lanceur supprime le fichier du moteur s'il dépasse le seuil de ce PC.

| Mémoire du PC | Seuil |
| --- | --- |
| 16 Go ou moins, ou inconnue | 8 Go |
| jusqu'à 32 Go | 16 Go |
| plus de 32 Go | 32 Go |

Quand une nouvelle version de Indica prépare de nouveau les shaders, le lanceur supprime le fichier une fois, à son premier démarrage : la préparation en remplit un nouveau.

Un fichier que Windows tient encore est renommé `.old`, puis supprimé au prochain démarrage du lanceur. Seuls les fichiers du moteur sont touchés, à leur nom exact.

Paramètres › Shaders et stockage › **Cache du pilote NVIDIA** › **Vider…** le supprime tout de suite : le pilote le recrée au prochain lancement du jeu.

## Sans carte NVIDIA

Avec une carte AMD ou Intel, il n'y a pas de profil : ni les lignes **Pilote NVIDIA**, ni **Cache du pilote NVIDIA** ne s'affichent. Les propres paramètres du pilote s'appliquent.
