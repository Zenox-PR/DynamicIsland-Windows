# P7 — Presse-papiers et fichiers

État au 27 décembre 2026 : implémenté, contrôles automatiques réussis, **aucun essai physique** (copie réelle, glisser-déposer, sélecteur de fichiers).

## Presse-papiers

Désactivé par défaut. L'activation (tuile de l'Accueil, menu de l'icône ou Réglages) demande un accord explicite, « Non » présélectionné. Cet accord est mémorisé ; la désactivation retire l'écoute Windows et efface l'historique.

- En mémoire uniquement : 12 éléments, 4 000 caractères chacun, 30 minutes au plus, texte seul. Rien sur disque, rien sur le réseau.
- Écoute par `AddClipboardFormatListener` (événementielle) ; lecture sur un thread dédié ; une seule minuterie pour la prochaine expiration.
- Page : clic sur une ligne pour recopier, ✕ pour retirer, Vider. La recopie demande à Windows de ne pas la synchroniser dans le cloud.
- Ignorés : contenus marqués `ExcludeClipboardContentFromMonitorProcessing`, `Clipboard Viewer Ignore` ou `CanIncludeInClipboardHistory=0`, clés privées, marqueurs `password=`, `secret=`, etc., jetons à préfixe connu, JWT, numéros de carte (Luhn), mot isolé mêlant minuscules, majuscules, chiffres et symboles.

**Limite importante :** la détection ne peut pas être parfaite. Un mot de passe sans symbole, une phrase secrète ou un code court sont conservés comme du texte ordinaire et visibles à l'écran sur la page.

## Fichiers

Références seulement, dans `files.ini` à côté de `settings.ini` (32 au plus, écriture atomique, format `version=1` puis `id|chemin`). Aucun fichier n'est copié, déplacé ni supprimé : **retirer une référence laisse l'original intact**.

- Ajout : glisser-déposer sur l'encoche (repliée, tenir le fichier immobile dessus environ 1 s pour qu'elle s'ouvre), ou « + Ajouter » (Fichiers… / Dossiers…). Chemins locaux seulement ; réseau et périphériques refusés.
- Ouverture : dossiers et documents passifs d'une liste fermée (PDF, images, audio, vidéo, texte, bureautique sans macros, archives). Tout le reste (programmes, scripts, `.lnk`, `.url`, HTML, types inconnus) est seulement montré dans l'Explorateur. « Voir » montre toujours sans ouvrir.
- Un original absent est signalé « introuvable » à l'ouverture de la page.
- Liste illisible : conservée telle quelle, jamais réécrite ; la renommer à la main pour repartir d'une liste vide.

Un panneau déplié se replie dès qu'on clique dans l'Explorateur pour commencer un glissement : la cible du dépôt est alors l'encoche compacte.

## Verrou Windows Hello

Actif par défaut (`protect_private`). Les pages Presse-papiers et Fichiers restent masquées tant que Windows Hello n'a pas validé, puis pendant 2 minutes après la dernière action. Elles se referment aussi au verrouillage de la session et à la reprise après veille. La demande ne part que d'un clic ou d'une commande, jamais du survol ni du démarrage. Le code est saisi dans la fenêtre de Windows : l'application ne le voit pas.

- Couper l'interrupteur (Réglages > Confidentialité) demande d'abord Windows Hello.
- **Sans code PIN ni autre méthode Hello**, les pages restent masquées et indiquent où en créer un (Paramètres > Comptes > Options de connexion). Dans ce seul cas, l'interrupteur peut être coupé sans vérification.

**Limites :** c'est un masque à l'écran, pas un chiffrement. `files.ini` reste lisible sur le disque, et `settings.ini` peut être modifié à la main par quiconque utilise la session.

## Contrôles réalisés

Tests purs (bornes, expiration, filtrage, format), test d'application avec worker réel (ajout, liste cassée préservée), et `tests/clipboard_isolated.rs` dans une station de fenêtres privée : **le presse-papiers de l'utilisateur n'est ni lu ni modifié**. `scripts/verify-panels.ps1` retire une référence sur le binaire réel et vérifie que les originaux restent. L'écoute réelle du presse-papiers n'a pas été activée sur le binaire.

## Essais manuels à faire

1. Activer, refuser, puis activer ; copier du texte et le recopier depuis la page.
2. Copier un mot de passe depuis un gestionnaire : il ne doit pas apparaître.
3. Désactiver puis réactiver : historique vide.
4. Déposer un fichier et un dossier sur le compact ; ouvrir, « Voir », retirer.
5. « + Ajouter » avec plusieurs fichiers ; renommer un original et rouvrir la page.
