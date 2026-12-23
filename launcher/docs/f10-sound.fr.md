# Son

`Docs / Menu en jeu (F10) / Son`

Où sort le son, à quel volume, et quoi faire quand il craque.

| Paramètre | Ce qu'il fait | Choix | Par défaut | S'applique |
| --- | --- | --- | --- | --- |
| **Sortie audio** | Si elle est débranchée, la sortie par défaut de Windows prend le relais. La changer coupe le son environ une seconde. | Par défaut (Windows), ou une sortie que liste Windows | Par défaut (Windows) | tout de suite |
| **Volume** | Le même que le curseur du jeu dans le mélangeur de volume de Windows. | 0 % à 100 %, par 5 | 100 % | tout de suite |
| **Couper le son en arrière-plan** | Silence tant qu'une autre fenêtre est au premier plan. | Désactivé, Activé | Désactivé | tout de suite |
| **Haut-parleurs** | Auto suit la sortie audio. Changer coupe le son environ une seconde. | Auto, Stéréo, 5.1, 7.1 | Auto | tout de suite |
| **Latence audio** | Sûre ajoute 43 ms pour éviter les craquements quand le processeur est chargé. | Auto, Faible, Sûre | Auto | tout de suite |

Quand le son sort ailleurs que sur la sortie choisie, une ligne sous **Sortie audio** dit laquelle joue. Soit la vôtre est débranchée, soit elle ne peut pas lire le son du jeu : c'est le cas de certaines sorties virtuelles, et de toute sortie qu'un autre programme utilise en mode exclusif. Le jeu réessaie votre sortie après 5, 15 et 60 secondes, puis chaque minute, et y revient de lui-même.
