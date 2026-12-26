# Glossaire

[English](../en/glossary.md)

Spillway organise le travail en trois niveaux : **environnement → projet → workspace** (« atelier »
dans l'interface en français).

| Terme | Sens | Dans le code |
|---|---|---|
| **Environnement** | Une machine qui fait tourner des agents et des tests : un serveur distant, un poste de travail ou une machine virtuelle. Elle a un nom choisi par l'opérateur et ses propres limites (CPU, RAM, tests et agents en parallèle), communes à tous ses projets. Son adresse est « l'adresse d'environnement ». | `environment` |
| **Projet** | Un dépôt Git déployé sur un environnement, avec son dossier `.spillway/` (fichier de définition, fichier de verrou, hook). Un environnement porte plusieurs projets. | `project` |
| **Workspace** (atelier) | Ce qu'une branche ou un ticket fait tourner dans un projet : son worktree Git, son application lancée (conteneurs) et son URL HTTPS. Un projet a plusieurs workspaces. | `workspace` |

Exemple : environnement `dev-server-1`, projet `example-website`, workspace `ticket-47`, joignable à
`https://ticket-47.dev.example.com`.

## Remarques

- On n'emploie pas « hôte » pour la machine. Le binaire qui tourne sur chaque environnement est
  `spillway-env` (d'abord prévu sous le nom `spillway-host`) : `spillway-env setup`,
  `spillway-env workspace up|down|list|stats`. L'outillage Bash provisoire
  ([scripts/vps-dev-setup/](../../scripts/vps-dev-setup/README.md)) porte le même nom de programme,
  avec `workspace ls` au lieu de `list`.
- « Workspace » a remplacé « space » le 2026-12-19, pour éviter la confusion avec les spaces d'autres
  outils (comme herdr) utilisés à côté de Spillway.
- On n'emploie pas non plus « VPS » : un environnement n'est pas forcément un VPS.
<!-- translates: 01621e809b46960ee9fd67070fa7ac19a1315e94 -->
