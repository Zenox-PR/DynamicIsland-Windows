# Clics traversants de l'encoche repliée

27 décembre 2026. Problème : l'encoche recouvrait les onglets et les favoris du navigateur, qu'on ne pouvait plus cliquer. Choix de l'utilisateur : « clic rapide » derrière, immobilité pour ouvrir.

## Comportement

- Repliée (bannière d'alerte comprise), l'encoche ne reçoit aucun clic : il va à la fenêtre située dessous.
- La souris immobile dessus environ 1 s l'ouvre, sans prendre le clavier. Un mouvement de plus de 4 DIP relance le délai.
- Après un clic ou la molette à cet endroit, ou après sa fermeture sous le curseur, rien ne s'ouvre tant que la souris n'est pas repartie.
- Ouverte, elle reçoit les clics normalement et se referme quand la souris part (sauf après un clic à l'intérieur).
- Bouton tenu : elle ne s'ouvre que si le module Fichiers est actif et que l'appui a commencé ailleurs, pour y déposer un fichier.
- Réglage : Réglages › Général › « Cliquer à travers l'encoche repliée » (`click_through=false` quand il est coupé). Coupé, le survol et le clic d'avant reviennent.

## Fonctionnement

`WS_EX_TRANSPARENT` sur la fenêtre en couches tant qu'elle est repliée. Elle ne reçoit alors plus de messages souris : l'entrée brute Windows (`RIDEV_INPUTSINK`) signale la souris, sur événement, seulement dans cet état. Aucune interrogation périodique, aucun crochet ajouté, aucun événement consommé. La décision est dans `island-core/src/dwell.rs`, l'adaptation dans `island-windows/src/click_through.rs`.

## Limites

- L'onglet reste caché sous l'encoche : on le clique sans le voir.
- Le clic droit et Ctrl + glisser sur l'encoche repliée vont derrière : passer par l'icône système, ou ouvrir l'encoche.
- Quand une application lancée en administrateur est au premier plan, Windows peut ne pas transmettre la souris : l'encoche ne s'ouvre alors pas au survol (non essayé).
- Au toucher, un appui traverse aussi ; l'ouverture tactile n'est pas prévue.

## Contrôles

Tests Rust (délai, clic, style de fenêtre) et `scripts/verify-click-through.ps1`. Non essayés à la main : le ressenti du délai, le glisser-déposer d'un fichier, le pavé tactile, les fenêtres administrateur.
