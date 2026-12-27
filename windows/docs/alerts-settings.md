# P8 et P9 — Alertes et réglages

État au 27 décembre 2026 : implémenté. La bannière de fin de minuteur et la taille 130 % sont contrôlées sur le binaire réel ; les autres alertes, la fenêtre de réglages utilisée à la main et le démarrage automatique ne sont pas certifiés.

## Alertes internes (P8)

Le compact s'élargit à 300 × 32 DIP, sans changer de hauteur ni prendre le focus. Un clic ouvre la page concernée.

| Alerte | Priorité | Durée |
|---|---|---|
| Minuteur terminé | importante | 8 s |
| Batterie à 20 % puis 10 % | importante | 8 s |
| Secteur branché / débranché | information | 3 s |
| Fichiers ajoutés (page non ouverte) | information | 3 s |

Encoche masquée, plein écran, concentration ou panneau ouvert : les informations sont abandonnées, les alertes importantes attendent jusqu'à 10 minutes. La notification Windows du minuteur est conservée. Décocher « Alertes et notification » (mode silencieux) coupe les deux.

**Notifications d'autres applications : non réalisées.** `UserNotificationListener` demande une identité de paquet et une capacité déclarée ([documentation](https://learn.microsoft.com/en-us/windows/apps/develop/notifications/app-notifications/notification-listener)). Cela impliquerait un empaquetage et un certificat, hors autorisation actuelle. Aucun contournement, aucun compte connecté.

## Fenêtre Réglages (P9)

Ouverte par « Réglages… » (Accueil ou icône système). Fenêtre Windows normale, non prioritaire, à la manière des Réglages de macOS : barre latérale (Général, Apparence, Modules, Minuteurs, Confidentialité), listes groupées, interrupteurs et contrôles segmentés. **Chaque changement s'applique aussitôt** ; un champ s'applique avec Entrée ou en le quittant. Une valeur refusée revient à celle en vigueur, avec la raison en bas de la fenêtre. Les contrôles restent des boutons et champs Windows, repeints par l'application (clavier et lecteurs d'écran ; ces derniers n'ont pas été essayés).

« Musique sur l'écran verrouillé » : Petit (défaut) ou Grand ([détails](lock-screen.md)). Confidentialité > « Reconnaissance faciale » > « Configurer… » ouvre les options de connexion de Windows ; l'application ne détecte pas la caméra, Windows dit lui-même si elle convient. « Ouvrir au survol » et « Infos au repos » (encoche repliée), activés par défaut et écrits dans `settings.ini` seulement s'ils sont désactivés. Taille (90, 100, 115, 130 %), accent (5 couleurs), animations de l'encoche (normales, rapides, désactivées ; le réglage Windows reste respecté), alertes, six modules, durées des minuteurs, deux raccourcis clavier globaux, démarrage avec Windows, vider le presse-papiers, recentrer, réinitialiser (avec confirmation ; raccourcis, références de fichiers et démarrage non touchés).

Les thèmes de fond ne sont pas proposés : seul le noir satiné existe. La position se règle en déplaçant l'encoche.

### Démarrage automatique

**Désactivé par défaut.** Cocher la case puis Enregistrer écrit la valeur `DynamicIsland` sous `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` ; décocher la supprime. La case est grisée quand `ISLAND_SETTINGS_PATH` est défini (tests et bancs). **L'écriture réelle dans le registre n'a jamais été exécutée.** Si l'exécutable est déplacé, décocher puis recocher.

### Préférences

`version=7` n'est écrit que si un nouveau réglage quitte sa valeur par défaut ; sinon l'ancien format est conservé. Les versions 1 à 6 restent lues. Un ancien binaire ne lit pas un fichier v7 : revenir aux valeurs par défaut avant un retour arrière.

## Essais manuels à faire

1. Fin d'un minuteur encoche visible, masquée, en concentration et en plein écran.
2. Brancher et débrancher le secteur.
3. Chaque réglage, puis redémarrage de l'application.
4. Raccourci déjà pris par une autre application.
5. Démarrage avec Windows : cocher, vérifier à la prochaine session, décocher.
6. Déplacer la fenêtre Réglages entre deux écrans d'échelles différentes.
