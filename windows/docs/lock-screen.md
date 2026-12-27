# Musique sur l'écran de verrouillage

Réglages > Général > « Musique sur l'écran verrouillé » : **Petit** ou **Grand**.

- **Petit** (par défaut) : l'application ne touche pas à votre image. Le petit lecteur visible sur l'écran verrouillé est celui de Windows.
- **Grand** : la pochette occupe l'image de verrouillage, comme ci-dessous.

Le choix se fait dans les Réglages : l'écran verrouillé ne transmet aucun clic aux applications, on ne peut donc pas toucher la pochette pour l'agrandir.

## Ce que fait « Grand »

Pendant qu'une musique avec pochette est en lecture, l'image de verrouillage de Windows est remplacée par une image fixe : pochette, titre, artiste, placés sous l'horloge de Windows. Ce n'est pas un lecteur : ni bouton, ni progression, ni animation.

| Situation | Effet |
|---|---|
| Nouveau morceau | image mise à jour après 1,5 s |
| Pause ou arrêt | votre image revient après 20 s |
| Vidéo, ou lecteur sans pochette | votre image reste (ou revient après 20 s) |
| Retour sur « Petit », module Média désactivé, application quittée, fin de session Windows | retour immédiat |
| Application arrêtée brutalement | retour au prochain lancement |

L'API utilisée est `Windows.System.UserProfile.LockScreen` ([documentation](https://learn.microsoft.com/en-us/uwp/api/windows.system.userprofile.lockscreen)). Aucun droit administrateur, aucun réseau.

## Votre image

Avant le premier remplacement, l'application note le fichier d'origine et en garde une copie dans `%LOCALAPPDATA%\DynamicIsland\lockscreen`. Elle redonne le fichier d'origine, ou la copie s'il a disparu. Si vous choisissez une autre image pendant la musique, la vôtre n'est pas écrasée. La copie reste dans ce dossier ; vous pouvez le supprimer quand « Petit » est choisi et votre image revenue.

## Limites

- Refusée quand Windows choisit lui-même l'image (« Windows à la une » ou diaporama) : choisissez « Image ».
- **Arrêt brutal** (Gestionnaire des tâches, coupure) : la pochette reste jusqu'au prochain lancement de l'application, qui n'est pas automatique par défaut.
- Windows peut garder les pochettes dans les « images récentes » des paramètres de l'écran de verrouillage.
- Un titre et un artiste affichés sur l'écran verrouillé sont visibles de toute personne devant le PC.
- **La netteté dépend du lecteur.** La pochette est gardée à 600 px au plus, mais un navigateur peut n'en donner qu'une vignette (mesuré : 150 × 84 avec Opera GX). Elle garde alors sa forme, sans rognage, et son agrandissement est limité à 3,5 fois ; elle reste un peu douce. L'application ne télécharge aucune image de remplacement.
- Fond tiré de la pochette (flouté, assombri sous les textes). Même rendu pour « Musique en grand si je m'absente ».
- L'image suit la taille de l'écran principal ; les autres écrans n'ont pas été étudiés.

## Essais à faire

1. Choisir « Grand », lancer une musique, attendre 2 s, verrouiller (Win+L) : la pochette s'affiche-t-elle, sans chevaucher l'horloge ?
2. PC verrouillé, laisser passer au morceau suivant : l'image change-t-elle ?
3. Mettre en pause, attendre 20 s, verrouiller : votre image est-elle revenue ?
4. Quitter l'application pendant la musique : votre image doit revenir.
5. Choisir « Petit » pendant la musique : votre image revient, seul le petit lecteur de Windows reste.
