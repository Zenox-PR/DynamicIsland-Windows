# P10 — Audit, limites et distribution locale

État au 27 décembre 2026. Fichiers téléchargeables construits en local ; aucune publication, aucun certificat.

L’application s’appelle **Galet** depuis la 0.2.0. Une installation « Dynamic Island » 0.1.0 est remplacée par l’installateur, et ses réglages sont repris au premier lancement.

## Construire les fichiers

`powershell -ExecutionPolicy Bypass -File scripts/package.ps1` (Inno Setup 6 nécessaire, ici la 6.7.3 installée par utilisateur avec winget). Le script produit dans `dist/` l'installateur, un ZIP sans installation et `SHA256SUMS.txt`, puis les copie dans `site/public/downloads/`.

Il compile à part (`target/dist/`) avec l'exécution C liée en statique, sans chemins locaux, et refuse d'empaqueter si le programme contient encore `VCRUNTIME`, `api-ms-win-crt` ou le profil Windows de la machine. Les licences des crates livrées et de la bibliothèque standard sont jointes.

## Ce qu'obtient une personne

- Windows 11 64 bits (`MinVersion=10.0.22000`) : les polices utilisées n'existent pas sous Windows 10.
- Installation par utilisateur dans `%LOCALAPPDATA%\Programs\Galet`, sans droits administrateur ; raccourci du menu Démarrer ; une île ouverte est quittée proprement avant une mise à jour ou la désinstallation.
- Premier lancement : message de bienvenue ; raccourcis par défaut limités à ce qui est présent sur le PC. Relancer l'application ouvre l'île déjà lancée.
- Désinstallation : retire le programme, le raccourci et l'entrée « Lancer avec Windows » de cette installation ; les données ne sont supprimées que si la personne répond Oui.

L'exécutable n'est **pas signé** : SmartScreen peut avertir, et le Contrôle intelligent des applications, s'il est activé, bloque sans exception par application ([Microsoft](https://support.microsoft.com/en-us/topic/what-is-smart-app-control-285ea03d-fa88-4d56-882e-6698afdb7003)). Une signature ou le Microsoft Store (non étudié) sont des décisions à part.

## Fichiers et données

Dans `%LOCALAPPDATA%\Galet` : `settings.ini`, `shortcuts.ini`, `files.ini`, et `lockscreen\` si la pochette sur l'écran de verrouillage a été utilisée (copie de votre image). Version ZIP : décocher « Lancer avec Windows », quitter par l'icône système, supprimer le dossier. Les fichiers référencés ne sont pas concernés.

## Vérifié le 27 décembre, sur une seule machine

Installation silencieuse, premier lancement avec un `LOCALAPPDATA` vierge (bienvenue, île affichée, second lancement qui l'ouvre), mise à jour par-dessus une île ouverte, désinstallation avec données conservées. Non vérifié : un autre PC ou un Windows neuf, les avertissements SmartScreen sur un fichier réellement téléchargé, l'assistant d'installation cliqué à la main, le message de suppression des données.

## Audit du 27 décembre

Corrigé pendant cette reprise :

- **boucle active** : une page système avec un seul indicateur périodique consommait environ un cœur entier ; test de non-régression et plafond CPU ajoutés au banc ;
- résultats de worker pouvant être écartés d'une file bornée ;
- textes expirés pouvant rester affichés après une veille ;
- fenêtre Réglages invisible si le programme était lancé « masqué », et non redimensionnée au changement d'échelle.

Constats sans correction : les seuls `unwrap` de production portent sur des verrous ; le code `unsafe` reste concentré dans `island-windows` et n'a pas été audité formellement ; les tests ne couvrent pas tous ses chemins.

Hors périmètre, à décider : l'éditeur de raccourcis s'affiche avec `ShowWindow` et pourrait être concerné par le même lancement « masqué » (non vérifié) ; le README annonce à la fois un dépôt public et « Aucune publication GitHub ».

## Non certifié

Essais physiques de toutes les nouveautés ; DPI dynamique et multi-écrans ; veille et reprise réelles ; jeux en plein écran exclusif ; redémarrage d'Explorer (non provoqué, à n'essayer qu'avec accord) ; lecteur d'écran et UI Automation (le panneau n'expose aucun fournisseur, seuls la fenêtre Réglages et les menus sont des contrôles natifs) ; contraste élevé ; endurance longue ; consommation GPU.
