# Documentation de Indica

`Docs / Vue d'ensemble`

Installer Indica, préparer un jeu, le régler pour votre PC, et trouver de l'aide quand quelque chose ne va pas.

**Sur cette page :** [Le lanceur](#le-lanceur) · [La page du jeu, les sauvegardes et les profils](#la-page-du-jeu-les-sauvegardes-et-les-profils) · [Mises à jour et confidentialité](#mises-à-jour-et-confidentialité) · [En jeu](#en-jeu) · [Mods, benchmark et agents IA](#mods-benchmark-et-agents-ia) · [Aide](#aide) · [Avant de commencer](#avant-de-commencer) · [Demander de l'aide](#demander-de-l-aide)

> [!NOTE]
> Indica ne contient aucun jeu. Il lance seulement un jeu que vous possédez, installé depuis votre propre copie légale. Indica ne fournit, ne télécharge ni ne modifie aucun fichier de jeu.

> [!NOTE]
> **Préversion publique Indica Classic 0.4.0 RC1 :** basée sur Coroq 1.6.1, tandis qu’Indica 0.3.3 reste la version stable actuelle et le flux de mise à jour par défaut. Indica Flow se trouve dans Graphismes juste au-dessus de Génération d’images (lanceur et F10). Consultez `RELEASE_NOTES.md` à côté du lanceur pour les nouveautés, l’installation, la mise à jour et les avertissements.

## Le lanceur

- [Paramètres conseillés](recommendations.fr.md) : Voir ce que le lanceur conseille pour votre PC, comment il le choisit, et l'appliquer à un jeu.
- [Profil NVIDIA et Réparer](nvidia-profile.fr.md) : Savoir ce que le profil du pilote NVIDIA règle pour le moteur, comment il reste en place, et ce que fait Réparer.

Pour lancer le lanceur avec Windows, ajoutez `--minimized` (la fenêtre démarre réduite) ou `--tray` (il attend dans la zone de notification) après `Indica.exe` dans le raccourci. Rouvrir Indica ramène la fenêtre.

## La page du jeu, les sauvegardes et les profils

- **Aperçu.** La page d’un jeu s’ouvre sur **Aperçu**. Ses faits affichent le temps de jeu, la dernière partie, la dernière sauvegarde et le dernier benchmark de ce jeu ; choisissez-en un pour ouvrir sa page. En dessous, une bande montre les captures d’écran récentes des sessions de ce jeu ; choisissez-en une pour l’ouvrir.
- **Captures d’écran et photos.** Dans **Sauvegardes**, **Captures d’écran** montre jusqu’à 12 des captures les plus récentes de `Pictures\Indica` et des copies conservées par Indica ; son menu permet de l’afficher dans son dossier ou de la supprimer après confirmation, et le lien du titre ouvre le dossier. **Photos du téléphone** montre jusqu’à 12 des photos les plus récentes enregistrées dans les dossiers de stockage des données du jeu : choisissez-en une pour l’afficher, ou utilisez son menu pour **Exporter en PNG…** ; **Tout exporter…** écrit les photos lisibles dans un dossier que vous choisissez et signale celles qui n’ont pas pu être lues. Les deux groupes comptent les éléments plus anciens non affichés.
- **Import manuel des sauvegardes et des données.** **Sauvegardes** › **Importer…** vous laisse choisir vous-même un dossier, un ZIP ou des fichiers seuls ; avant de remplacer vos sauvegardes, Indica copie celles que vous avez ici sous **Copies**. L’import manuel optionnel de l’accueil du premier lancement et de **Profils de joueur** prend le dossier `data` d’une installation précédente que vous sélectionnez vous-même : il importe uniquement les sauvegardes et le stockage validés, liste les fichiers ignorés par raison, et crée un nouveau profil tandis que le profil en cours reste utilisé et que les profils et sauvegardes existants ne sont pas modifiés. Il conserve d’abord une sauvegarde des réglages et revient en arrière en cas d’échec. Il ne recherche ni ne propose jamais d’import automatiquement ; les autres variantes sont inconnues et non prises en charge, et aucune compatibilité entre versions n’a été vérifiée en conditions réelles. Le guide de migration manuelle donne la correspondance des dossiers et les étapes de copie manuelle.
- **Profils et paquets de profil.** **Profils de joueur** liste le **Profil principal** et les profils de joueur et de point de départ nommés ; créez, utilisez, renommez ou supprimez-les ici. **Exporter le profil…** ne fonctionne que pour un profil de joueur (les profils de point de départ restent sur ce PC), et **Importer un profil…** crée un nouveau profil de joueur ; les deux sont indisponibles pendant une partie ou une préparation de shaders. Un paquet de profil (`.zip`) contient les sauvegardes, le nom et la date de création de ce profil, ainsi que ses réglages graphiques par profil ; les préréglages, touches, mods, modules QoL et bibliothèques globaux ne sont pas inclus. L’import vérifie le paquet, refuse un paquet endommagé, non sûr, invalide ou trop volumineux avant toute modification, crée un nouveau profil avec un nom libre tandis que le profil en cours reste utilisé et que les profils et sauvegardes existants ne sont pas écrasés, conserve d’abord une sauvegarde des réglages et revient en arrière en cas d’échec.

## Mises à jour et confidentialité

- **Mises à jour.** Paramètres › **Mises à jour** dit où en est votre version, avec un seul bouton pour l'étape suivante. Une nouvelle version se télécharge seule et s'installe quand vous redémarrez le lanceur ; **Nouvelles versions** peut aussi être sur **Seulement prévenir** ou **Ne pas chercher**. En général, seuls les fichiers qui ont changé sont téléchargés, et chacun est d'abord comparé à son SHA-256 publié.
- **Canal.** **Stable** n'a que les versions terminées, **Bêta** vient plus tôt, avec des changements encore en test, **Versions d'essai** a tout en premier, bugs compris.
- **Revenir en arrière.** La version d'avant une mise à jour reste sur ce PC : **Revenir à la …** la rétablit, sans rien télécharger. Vos sauvegardes, vos paramètres et vos shaders préparés restent.
- **Ce qui est envoyé.** Rien, sauf votre activité Discord lorsque l'interrupteur est activé dans Paramètres › **Confidentialité**. Indica utilise par défaut son application Discord officielle intégrée, ou un ID d'application Discord valide que vous configurez sur ce PC (`INDICA_DISCORD_APP_ID`), et n'envoie que votre activité et la durée de la session, jamais le nom du jeu ni rien de votre PC. Le lanceur ne va en ligne que pour ses mises à jour et pour réparer ses propres fichiers.

## En jeu

- [Menu en jeu (F10)](f10-menu.fr.md) : Ouvrir le menu en jeu au clavier ou à la manette, s'y déplacer, et trouver chaque paramètre de chaque page.

## Mods, benchmark et agents IA

- [Mods](mods.fr.md) : Ajouter des mods et des script hooks à un jeu, choisir leur ordre, et comprendre pourquoi l'un d'eux ne se charge pas.
- [Écrire un script hook](script-hooks.fr.md) : Le point d'entrée qu'appelle Indica dans un script hook, ses règles, et comment tester un hook.
- [Benchmark et résultats](benchmark.fr.md) : Mesurer un jeu sur ce PC avec l'outil de benchmark intégré, puis lire et comparer les résultats.

## Aide

- [Dépannage](troubleshooting.fr.md) : Le jeu s'arrête, se fige, montre des points orange, manque de mémoire ou ne trouve pas vos sauvegardes : ce que cela veut dire et quoi faire.
- [Journaux et rapports de plantage](crash-reports.fr.md) : Trouver les journaux, lire ce que dit le lanceur après un arrêt, et enregistrer un rapport à partager si vous le souhaitez.
- [Notes de version](../RELEASE_NOTES.md) : Les changements de la version actuelle de Indica.

## Avant de commencer

- **Votre propre jeu.** La version Xbox Series d'un jeu que vous possédez, dans un dossier de ce PC.
- **Windows.** Windows 10 21H2 (build 19044) ou plus récent, ou Windows 11. L'écriture directe en VRAM vient avec Windows 11 24H2.
- **Carte graphique.** Direct3D 12 avec le Shader Model 6.6 et les barrières avancées : NVIDIA GeForce GTX série 10, AMD Radeon RX série 5000, Intel Arc, ou plus récente. Les mesh shaders des GTX 10 et RX 5000 sont émulés, et le ray tracing y reste désactivé. 8 Go de mémoire vidéo ou plus sont conseillés.
- **Mémoire et processeur.** 16 Go de mémoire vive et 6 cœurs ou plus sont conseillés. Un jeu demande environ 34 Go, RAM et fichier d'échange compris : laissez Windows gérer le fichier d'échange.

Le lanceur vérifie tout cela à son premier démarrage, puis dans Paramètres › Ce PC, et dit ce qui manque.

## Demander de l'aide

Cherchez avec Ctrl K, ou consultez la page des versions d'Indica pour les actualités et mises à jour (lien dans Paramètres › À propos). **Aide**, en bas de la barre latérale, réunit les vérifications de ce PC, les derniers problèmes, ces guides et les journaux. **Signaler un problème**, en haut, prépare un rapport de vos journaux, enregistré en ZIP sur ce PC, que vous pouvez partager si vous le souhaitez.
