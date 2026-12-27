# Étape A — inventaire et installation proposée

Inventaire initial effectué le 3 novembre 2026. Ce document conserve la proposition initiale. L'installation a depuis été autorisée et réalisée ; voir le [rapport d'installation](installation-report.md) pour l'état actuel et les résultats.

## Inventaire confirmé

| Outil | Constat |
|---|---|
| Git | 2.56.0.windows.4 |
| VS Code | Commande `code` détectée ; version 1.143.1 constatée lors de l'analyse précédente |
| Visual Studio Build Tools | Composant C++ x86/x64 confirmé par vswhere, installation 18/BuildTools |
| MSVC | cl.exe présent sous VC/Tools/MSVC/14.51.36231/bin/Hostx64/x64 |
| SDK Windows | Include/10.0.26100.0 et rc.exe présents |
| Windows Performance Recorder | wpr.exe présent |
| Rust / Cargo / rustup | Non détectés dans le PATH ; rustup absent de l'emplacement utilisateur habituel |
| Rust Analyzer | Extension non détectée dans le répertoire d'extensions vérifié |
| Système | Windows x64, build 10.0.26300.0 |

La présence des compilateurs ne constitue pas encore une preuve de compilation Rust réussie. Cette vérification viendra après installation et validation du périmètre correspondant.

## Installation proposée — autorisation requise

Choix : profil minimal, complété par Rustfmt, Clippy et rust-src. Cargo, rustc et la bibliothèque standard sont inclus dans le profil minimal. rust-src fournit les sources standard utilisées par Rust Analyzer. L'extension officielle VS Code embarque le serveur Rust Analyzer ; pas besoin d'un second serveur autonome.

Commandes de la proposition initiale. Pour l'installation réalisée, le fichier a été conservé dans `artifacts/toolchain-setup/`, son absence de signature Authenticode a été signalée, son empreinte officielle comparée, puis son exécution explicitement autorisée par l'utilisateur. Ne pas réexécuter ces commandes sans besoin :

```powershell
$rustInstaller = Join-Path $env:TEMP 'dynamicisland-rustup-init.exe'
Invoke-WebRequest -Uri 'https://static.rust-lang.org/rustup/dist/x86_64-pc-windows-msvc/rustup-init.exe' -OutFile $rustInstaller
& $rustInstaller -y --default-host x86_64-pc-windows-msvc --default-toolchain stable --profile minimal --component rustfmt,clippy,rust-src
```

Puis installer l'extension officielle :

```powershell
code --install-extension rust-lang.rust-analyzer
```

Effets prévus : téléchargement depuis l'infrastructure officielle Rust et le Marketplace VS Code ; création des répertoires utilisateur `.cargo` et `.rustup` ; ajout de `.cargo/bin` au PATH utilisateur ; installation de l'extension dans le profil VS Code courant. Aucun changement global de compilateur C++, réinstallation du SDK ou élévation administrateur prévu. Si un prérequis supplémentaire est demandé, arrêter et en rendre compte.

Le profil minimal évite l'installation de la documentation HTML locale. Rustfmt et Clippy peuvent aussi être ajoutés à une installation existante par `rustup component add rustfmt clippy --toolchain stable` ; cette commande supplémentaire est inutile avec la commande initiale ci-dessus.

## Vérifications après installation

Ouvrir un nouveau terminal pour prendre en compte le PATH, puis :

```powershell
rustup show
rustc -Vv
cargo --version
cargo fmt --version
cargo clippy --version
rustup component list --installed
code --list-extensions --show-versions
```

Contrôler l'hôte x86_64-pc-windows-msvc, la toolchain stable et les composants. Consigner les versions réellement obtenues. La version exacte sera épinglée avant le prototype ; aucune version future n'est présumée ici.

Après ces vérifications, présenter les résultats et demander la validation distincte de B. Ne pas commencer le prototype sur la seule autorisation d'installation.

## Sources officielles vérifiées

- [Installation Rust](https://rust-lang.org/tools/install/)
- [Rustup sous Windows](https://rust-lang.github.io/rustup/installation/windows.html)
- [Profils Rustup](https://rust-lang.github.io/rustup/concepts/profiles.html)
- [Options de l'installateur Rustup](https://github.com/rust-lang/rustup/blob/main/src/cli/setup_mode.rs)
- [Installation Rust Analyzer](https://rust-analyzer.github.io/book/installation.html)
- [Extension officielle](https://marketplace.visualstudio.com/items?itemName=rust-lang.rust-analyzer)
- [CLI VS Code](https://code.visualstudio.com/docs/configure/command-line)
