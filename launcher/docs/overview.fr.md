# Documentation de Coroq

`Docs / Vue d'ensemble`

Installer Coroq, préparer un jeu, le régler pour votre PC, et trouver de l'aide quand quelque chose ne va pas.

**Sur cette page :** [Le lanceur](#le-lanceur) · [En jeu](#en-jeu) · [Mods, benchmark et agents IA](#mods-benchmark-et-agents-ia) · [Aide](#aide) · [Avant de commencer](#avant-de-commencer) · [Demander de l'aide](#demander-de-laide)

> [!NOTE]
> Coroq ne contient aucun jeu. Il lance seulement un jeu que vous possédez, installé depuis votre propre copie légale. Coroq ne fournit, ne télécharge ni ne modifie aucun fichier de jeu.

## Le lanceur

- [Réglages conseillés](recommendations.fr.md) : Voir ce que le lanceur conseille pour votre PC, comment il le choisit, et l'appliquer à un jeu.
- [Profil NVIDIA et Réparer](nvidia-profile.fr.md) : Savoir ce que le profil du pilote NVIDIA règle pour le moteur, comment il reste en place, et ce que fait Réparer.

Pour lancer le lanceur avec Windows, ajoutez `--minimized` (la fenêtre démarre réduite) ou `--tray` (il attend dans la zone de notification) après `Coroq.exe` dans le raccourci. Rouvrir Coroq ramène la fenêtre.

## En jeu

- [Menu en jeu (F10)](f10-menu.fr.md) : Ouvrir le menu en jeu au clavier ou à la manette, s'y déplacer, et trouver chaque réglage de chaque page.

## Mods, benchmark et agents IA

- [Mods](mods.fr.md) : Ajouter des mods et des script hooks à un jeu, choisir leur ordre, et comprendre pourquoi l'un d'eux ne se charge pas.
- [Écrire un script hook](script-hooks.fr.md) : Le point d'entrée qu'appelle Coroq dans un script hook, ses règles, et comment tester un hook.
- [Benchmark et résultats](benchmark.fr.md) : Mesurer un jeu sur ce PC avec l'outil de benchmark intégré, puis lire et comparer les résultats.

## Aide

- [Dépannage](troubleshooting.fr.md) : Le jeu s'arrête, se fige, montre des points orange ou manque de mémoire : ce que cela veut dire et quoi faire.
- [Journaux et rapports de plantage](crash-reports.fr.md) : Trouver les journaux, lire ce que dit le lanceur après un arrêt, et enregistrer un rapport à partager si vous le souhaitez.
- [Notes de version](../RELEASE_NOTES.md) : Les changements de la version actuelle de Coroq.

## Avant de commencer

- **Votre propre jeu.** La version Xbox Series d'un jeu que vous possédez, dans un dossier de ce PC.
- **Windows.** Windows 10 21H2 (build 19044) ou plus récent ; Windows 11 est conseillé.
- **Carte graphique.** Direct3D 12 avec le Shader Model 6.6 et les mesh shaders : NVIDIA GeForce RTX série 20, AMD Radeon RX série 6000, Intel Arc, ou plus récente. 8 Go de mémoire vidéo ou plus sont conseillés.
- **Mémoire et processeur.** 16 Go de mémoire vive et 6 cœurs ou plus sont conseillés. Un jeu demande environ 34 Go, RAM et fichier d'échange compris : laissez Windows gérer le fichier d'échange.

Le lanceur vérifie tout cela à son premier démarrage, puis dans Paramètres › Ce PC, et dit ce qui manque.

## Demander de l'aide

Cherchez avec Ctrl K, ou demandez sur le serveur Fluxer de Coroq (lien dans Paramètres › À propos). **Aide**, en bas de la barre latérale, réunit les vérifications de ce PC, les derniers problèmes, ces guides et les journaux. **Signaler un problème**, en haut, prépare un rapport de vos journaux, enregistré en ZIP sur ce PC, que vous pouvez partager si vous le souhaitez.
