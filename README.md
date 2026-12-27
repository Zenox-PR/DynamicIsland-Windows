<img src="site/public/galet.svg" alt="Logo Galet" width="96">

# Galet pour Windows

Anciennement « Dynamic Island ».

**[Télécharger pour Windows 11](https://zenox-pr.github.io/DynamicIsland-Windows/#telecharger)** · [Essayer en ligne](https://zenox-pr.github.io/DynamicIsland-Windows/demo/)

Le programme n’est pas signé par un certificat : Windows peut avertir au premier lancement. Les empreintes SHA-256 sont publiées à côté des fichiers.

Une encoche native et discrète pour Windows 11, développée en Rust, accompagnée d'un site pour l'essayer et comprendre son code.

> **Deux projets distincts dans ce dépôt.** L'application contrôle des fonctionnalités Windows ; le site en propose une simulation locale, sans accès aux sessions multimédias ou fichiers de votre ordinateur.

| Projet | Emplacement | Technologies | Démarrer |
|---|---|---|---|
| **Application Windows** | [`windows/`](windows/) | Rust, Win32, WinRT/GSMTC, GDI | [README application](windows/README.md) |
| **Site de démonstration** | [`site/`](site/) | Next.js, React, TypeScript | [README site](site/README.md) |

```text
windows/                 Application native Windows 11 x64
  crates/island-core/    États et logique métier
  crates/island-ui/      Géométrie et rendu
  crates/island-windows/ Adaptateurs Windows
  crates/island-app/     Exécutable
  docs/                 Architecture et rapports techniques
site/                    Site web indépendant
  app/                   Accueil, démo, documentation, code, histoire
  simulation/            Modèle de simulation navigateur
  generated/             Extraits du véritable code Rust
LICENSE                  PolyForm Noncommercial 1.0.0
```

## Ce que fait l'application

Une encoche en haut de l'écran : musique en cours, minuteurs et Pomodoro, raccourcis, état du PC, historique du presse-papiers (désactivé par défaut) et fichiers gardés sous la main. Repliée, elle laisse passer les clics. Menus et réglages sombres, Windows Hello en option pour masquer les textes et fichiers, pochette en grand écran ou sur l'écran verrouillé.

Aucun compte, aucun serveur, aucune télémétrie. Tout reste sur le PC.

## Ce que montre le site

La présentation, un bureau manipulable qui imite l'encoche, l'architecture et des extraits du code Rust. Le site n'accède à rien sur votre ordinateur. Il n'est pas déployé automatiquement par ce dépôt : la branche `gh-pages` contient l'export publié et les fichiers à télécharger.

## État

Version 0.2.0. Tests automatiques : 118 tests Rust réussis (2 ignorés), 7 tests Node et 33 contrôles navigateur. Installation, mise à jour et désinstallation essayées sur une seule machine. Voir les [limites de la distribution](windows/docs/distribution.md) et les [documents techniques](windows/docs/).

## Licence — usage non commercial

Le code original de l'application et du site est distribué sous [PolyForm Noncommercial 1.0.0](LICENSE). Les usages non commerciaux, modifications et redistributions sont permis dans les conditions de cette licence. Aucun droit d'exploitation commerciale n'est accordé par cette licence ; une autorisation distincte du titulaire est nécessaire pour un usage non couvert.

Le code est **source disponible**, et n'est pas présenté comme une licence open source OSI. Les dépendances tierces conservent leurs propres licences : voir [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md). Le texte anglais de LICENSE fait foi ; ce résumé ne le remplace pas.

Projet indépendant, sans affiliation à Apple ou Microsoft. Les noms de produits appartiennent à leurs titulaires respectifs.
