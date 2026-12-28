# Spillway

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="crates/spillway/ui/src/assets/logotype-on-dark.svg">
  <img src="crates/spillway/ui/src/assets/logotype-on-light.svg" alt="" width="324" height="96">
</picture>

[English](README.md)

Un système réutilisable de développement multi-agents, écrit en Rust (cinq binaires : `spillway`,
`spillway-env`, `spillway-orchestrator`, `spillway-project`, `spillway-log`). Les projets reçoivent les
fichiers gérés de Spillway par `spillway-project`, qui épingle la version de Spillway de chaque projet
dans un fichier de verrou ; la mise à niveau est une commande explicite.

Les binaires Rust sont en cours d'écriture. Tant qu'ils ne sont pas livrés, l'outillage de référence d'un
environnement est constitué des scripts Bash de
[scripts/vps-dev-setup/](scripts/vps-dev-setup/README.md) (en anglais).

| Binaire | Où il tourne | Ce qui fonctionne aujourd'hui |
| --- | --- | --- |
| `spillway` | le poste de l'opérateur | `env`, `workspace`, `github`, `project`, `task`, `routing` ; `orchestrator` est fait en partie (`assign`, `status`) |
| `spillway-env` | tous les environnements | workspaces, worktrees, routes, dépôts, identité, fournisseurs et sessions d'agents, tests sur le runner, runs d'un runner, mesures, demandes, `setup`, `install` et `self-update` |
| `spillway-orchestrator` | le poste, ou les environnements qui ont ce rôle | `routing pick`, `serve` (tâches, sessions d'agents, tests, revues), `rpc`, `service` |
| `spillway-project` | poste, runners, CI | `init`, `sync`, `check`, `agents`, `upgrade`, `prune`, `brief` |
| `spillway-log` | tous les environnements | le journal des tentatives et ses chiffres |

`--help` sur chacun liste ses commandes.

## Documentation

En [français](docs/fr/README.md) et en [anglais](docs/en/README.md) : commencez par
[démarrer](docs/fr/guide/start.md). Les mêmes pages forment un site, construit avec
[mdBook](https://rust-lang.github.io/mdBook/) par `scripts/docs/build.sh` et publié sur GitHub Pages
depuis `main` une fois Pages activé pour le dépôt. Le site montre aussi le design system (Storybook),
une copie par version, construite par `scripts/docs/design-system.sh`.

| Guide | Sujet |
| --- | --- |
| [Démarrer](docs/fr/guide/start.md) | du premier lancement au premier atelier |
| [Configurer GitHub](docs/fr/guide/github.md) | votre GitHub App et votre compte |
| [Dépannage](docs/fr/guide/troubleshooting.md) | les messages, et quoi faire |
| [Installer et mettre à jour](docs/fr/install.md) | les binaires d'un environnement |
| [Application de bureau](docs/fr/desktop.md) | compiler et lancer l'interface |
| [Toutes les pages](docs/fr/README.md) | les commandes, l'orchestrateur, le choix des modèles |
| [Releases](docs/fr/releases.md) | étiqueter, signer, publier ; la clé des releases |
| [Vue de l'application](crates/spillway/ui/README.md) | l'interface de l'application de bureau (données fictives dans un navigateur ; en anglais) |

## Contenu

- Workspace Rust (`Cargo.toml`, `crates/`) : un dépôt, un workspace Cargo, une version. Dix crates : les
  cinq binaires `spillway`, `spillway-env`, `spillway-orchestrator`, `spillway-project`, `spillway-log`, et
  les bibliothèques partagées `spillway-common` (types du contrat entre le client, l'orchestrateur et
  `spillway-env`), `spillway-engine` (abstraction du moteur de conteneurs), `spillway-routing` (matrice des
  modèles), `spillway-ui-data` (données de l'application de bureau) et `spillway-ui-commands` (ses
  commandes). La coque Tauri de l'application est un workspace à part
  ([application](docs/fr/desktop.md)). La CI (`.github/workflows/ci.yml`) compile, teste et analyse les pull
  requests et les pushs sur `main` et `develop`, et sur une étiquette de version (`v*`) prépare le brouillon
  d'une release pour Linux et Windows, sur x86_64 et ARM64, avec ses sommes de contrôle SHA-256, que
  l'opérateur signe et publie ([releases](docs/fr/releases.md)).
- [scripts/vps-dev-setup/](scripts/vps-dev-setup/README.md) : mettre en place et faire tourner un
  environnement de développement distant (SSH par Tailscale uniquement, Podman sans root, Traefik avec un
  certificat générique, un workspace par branche). Outillage Bash provisoire ; le `spillway-env` en Rust
  remplacera le `spillway-env` en Bash sous le même nom.

## Licence

Copyright The Spillway authors. Spillway est sous [licence Apache 2.0](LICENSE).

Une exception : les fichiers que `spillway-project` copie dans un projet (définitions et instructions des
agents, hook pre-push, schéma de la définition) sont sous
[MIT-0](crates/spillway-project/LICENSE-MIT-0), qui ne demande rien, pas même une mention. Votre projet garde
sa propre licence.

Chaque release est accompagnée des licences de ses dépendances, dans `THIRD-PARTY-LICENSES.txt`
([comment](docs/fr/releases.md#les-licences-des-dépendances)).

<!-- translates: 230b95f4d04c051555277d99a50ebe330db5ce82 -->
