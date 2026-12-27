# Rapport d'installation et de vérification — 3 novembre 2026

## Résultat

Environnement Rust installé et vérifié pour Windows MSVC x64. Le programme minimal compile en mode release et s'exécute avec le message attendu. Ce rapport conserve l'historique de l'installation ; B a ensuite été autorisée. Voir [le rapport du prototype](prototype-report.md) pour les travaux suivants.

## Provenance et autorisation

- Installateur : https://static.rust-lang.org/rustup/dist/x86_64-pc-windows-msvc/rustup-init.exe
- Empreinte officielle : https://static.rust-lang.org/rustup/dist/x86_64-pc-windows-msvc/rustup-init.exe.sha256
- SHA-256 : `38027D51D69A5D05493627A0634DBEA52D6CD793C8F072D2373D3F4163EEC7DB`.
- Signature Authenticode absente (`NotSigned`) ; arrêt initial respecté, puis exécution explicitement autorisée par l'utilisateur après comparaison de l'empreinte officielle.
- Empreinte officielle récupérée en HTTPS avec validation TLS standard et sans redirection (HTTP 200). Empreinte du fichier local recontrôlée immédiatement avant exécution.

## Installation réalisée

Installateur vérifié exécuté avec `-y --default-host x86_64-pc-windows-msvc --default-toolchain stable --profile minimal --component rustfmt,clippy,rust-src`.

Extension installée avec le CLI VS Code : `code --install-extension rust-lang.rust-analyzer`.

Les deux installations se sont terminées avec le code de sortie 0. Le profil minimal ne comprend pas la documentation HTML locale. Le serveur Rust Analyzer est fourni par l'extension officielle ; aucun second serveur n'a été ajouté via Rustup.

| Composant | Version / état vérifié |
|---|---|
| rustup | 1.29.3 (edbc831ce, 2026-11-02) |
| rustc | 1.99.1 (58cf8f9c3, 2026-10-13) |
| Cargo | 1.99.1 (5f94df478, 2026-08-27) |
| Rustfmt | 1.10.0-stable |
| Clippy | 0.1.99 |
| rust-src | Installé pour la toolchain 1.99.1 ; fichier source de std présent |
| rust-std | Installé pour x86_64-pc-windows-msvc |
| Rust Analyzer, extension | rust-lang.rust-analyzer 0.3.3105, win32-x64 |
| Rust Analyzer, serveur | 0.3.3105-standalone (b98172d80f, 2026-11-01) |
| Toolchain par défaut | stable-x86_64-pc-windows-msvc |
| LLVM embarqué | 23.1.1 |

Rustup et les outils sont dans les répertoires utilisateur `.cargo` et `.rustup`. `.cargo/bin` figure bien dans le PATH utilisateur. Les processus déjà ouverts peuvent nécessiter un nouveau terminal ou le redémarrage de VS Code pour reprendre ce PATH. Pendant les vérifications, le PATH a été actualisé uniquement pour les commandes lancées.

## Vérifications réussies

Le projet isolé `artifacts/toolchain-smoke/` n'a aucune dépendance externe, n'est pas publiable et ne contient aucune fonction de l'encoche. Sa compilation échoue explicitement si la cible n'est pas Windows MSVC x64.

| Vérification | Résultat |
|---|---|
| rustup show, rustc -Vv et versions des outils | Hôte, toolchain et versions confirmés |
| rustup component list --installed | Six composants attendus présents |
| cargo fmt -- --check | Succès, code 0 |
| cargo clippy --offline --all-targets -- -D warnings | Succès, code 0, aucun avertissement Rust |
| cargo build --offline --release --target x86_64-pc-windows-msvc | Compilation et édition de liens réussies, code 0 |
| Exécution directe de toolchain-smoke.exe | Sortie `Rust MSVC x64 OK`, code 0 |
| Métadonnées de l'extension | Éditeur rust-lang, version et plateforme confirmés |
| Serveur Rust Analyzer --version | Démarrage réussi |
| Analyse Rust Analyzer du programme minimal | Succès après adaptation du dossier temporaire du test, code 0 |

Le build release a annoncé 1,91 s ; il s'agit d'une observation ponctuelle sur un programme minimal, pas d'un benchmark du futur produit.

## Erreurs et avertissements rencontrés

1. Le CLI de VS Code a émis l'avertissement Node.js `DEP0169` sur `url.parse()`. L'installation de l'extension a néanmoins réussi. Aucun réglage de VS Code ou de Node n'a été modifié pour masquer cet avertissement.
2. Le premier test de diagnostics Rust Analyzer a échoué : Cargo interprétait les accolades du chemin temporaire du bac à sable comme une variable dans `resolver.lockfile-path`. L'analyse incomplète signalait aussi une macro standard non résolue. Le même test a réussi avec TEMP et TMP dirigés vers `artifacts/toolchain-setup/diagnostic-temp/` pour ce seul processus et ses enfants. Aucun changement persistant des variables Windows n'a été effectué. Les journaux des deux essais sont conservés.
3. Lors de l'analyse réussie, Rust Analyzer signale seulement une indication faible `inactive_code` sur le garde de compilation réservé aux cibles incompatibles : c'est attendu pour la cible MSVC x64 correcte. Aucune erreur d'analyse restante.

Le test du serveur ne constitue pas une validation manuelle de l'autocomplétion dans l'interface de VS Code. Le problème de chemin temporaire peut réapparaître dans un environnement dont TEMP contient des accolades ; le contournement reste limité au test et documenté.

## Conservation de l'environnement existant

Aucun installateur Visual Studio/C++ ou Windows SDK n'a été lancé. Les empreintes SHA-256 avant/après sont identiques pour les fichiers témoins `cl.exe`, `link.exe`, `rc.exe` et `kernel32.lib`. Ce contrôle porte sur ces quatre fichiers, sans prétendre auditer l'intégralité des installations Windows.

Aucun certificat, service, démarrage automatique ou dépôt GitHub n'a été créé. Aucune publication ni configuration de remote n'a été effectuée.

## Preuves locales

Fichiers ignorés par Git, conservés dans `artifacts/toolchain-setup/` :

- `rustup-install.log`
- `rust-analyzer-install.log`
- `smoke-results.log`
- `rust-analyzer-diagnostics.log` (échec initial)
- `rust-analyzer-diagnostics-retry.log` (succès)
- `windows-tools-before.json`

Le binaire de vérification est dans `artifacts/toolchain-smoke/target/x86_64-pc-windows-msvc/release/`. Il n'est pas une application Dynamic Island.

## Suite proposée

Attendre la validation explicite de l'étape B. Ensuite seulement : créer le workspace applicatif, épingler Rust 1.99.1 et les dépendances retenues, puis implémenter et mesurer l'encoche minimale selon les documents d'architecture et de validation.
