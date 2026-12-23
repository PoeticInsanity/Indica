# Son

`Docs / Menu en jeu (F10) / Son`

Où sort le son, à quel volume, et quoi faire quand il craque.

| Paramètre | Ce qu'il fait | Choix | Par défaut | S'applique |
| --- | --- | --- | --- | --- |
| **Sortie audio** | Si vous la débranchez, celle de Windows prend le relais. En changer coupe le son environ 1 s. | Par défaut (Windows), ou une sortie que liste Windows | Par défaut (Windows) | tout de suite |
| **Volume** | Le même que le curseur du jeu dans le mélangeur de volume de Windows. | 0 % à 100 %, par 5 | 100 % | tout de suite |
| **Couper le son en arrière-plan** | Silence tant qu'une autre fenêtre est au premier plan. | Désactivé, Activé | Désactivé | tout de suite |
| **Haut-parleurs** | Auto : ceux de votre sortie. En changer coupe le son environ 1 s. | Auto, Stéréo, 5.1, 7.1 | Auto | tout de suite |
| **Latence audio** | Sûre ajoute 43 ms pour éviter les craquements quand le processeur est chargé. | Auto, Faible, Sûre | Auto | tout de suite |

Quand le son sort ailleurs que sur la sortie choisie, une ligne sous **Sortie audio** dit laquelle joue. Soit la vôtre est débranchée, soit elle refuse le son du jeu : certaines sorties virtuelles le font, et n'importe laquelle peut le faire tant qu'un autre programme la garde pour lui. Le jeu redemande à une sortie qui refuse après 5, 15 et 60 secondes, puis chaque minute, et y revient de lui-même.
