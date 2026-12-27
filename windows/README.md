# Application native — Dynamic Island Windows

[Accueil du dépôt](../README.md) · [Site de démonstration](../site/README.md)

Windows 11 x64, en Rust. Aucun WebView ni serveur. Rendu GDI, fenêtre flottante Win32 et sessions multimédias Windows.

## Installer

Télécharger l'installateur ou le ZIP depuis [le site](https://zenox-pr.github.io/DynamicIsland-Windows/#telecharger).

## Compiler et lancer

Prérequis : Windows 11 x64, Rust stable compatible avec `rust-version = 1.99`, outils MSVC C++ et SDK Windows.

```powershell
cd windows
cargo build --release --locked
.\target\release\dynamic-island.exe
```

Les fichiers à distribuer se construisent avec `scripts/package.ps1` (Inno Setup 6) : voir [distribution](docs/distribution.md).

## Utiliser

- Poser la souris sur l'encoche environ une seconde pour l'ouvrir ; repliée, elle laisse passer les clics.
- Menu, réglages et Quitter : clic droit sur l'icône près de l'horloge.
- Lancement avec Windows : facultatif, désactivé par défaut.

## Vérifier

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --release --locked -- -D warnings
cargo test --workspace --release --locked
```

Les tests de fenêtres demandent un bureau Windows interactif. [Architecture](docs/architecture.md), [clics traversants](docs/click-through.md), [multimédia](docs/media.md), [raccourcis](docs/launcher.md), [presse-papiers et fichiers](docs/clipboard-files.md), [écran verrouillé](docs/lock-screen.md).

## Licence

[PolyForm Noncommercial 1.0.0](../LICENSE), pour le code original. Aucune autorisation commerciale accordée. Dépendances sous leurs licences respectives.
