# Documentation de Spillway

[English](../en/README.md)

Spillway met en place et pilote des environnements de développement où des agents IA travaillent sur
vos projets : un atelier isolé par branche, des tests envoyés sur d'autres machines, un modèle choisi
pour chaque tâche.

Le logiciel est en cours de développement et aucune release n'est encore publiée : d'ici là,
compilez les programmes depuis les sources ([application de bureau](desktop.md#compiler-sous-linux)).
Ces pages décrivent ce que le code fait aujourd'hui.

## Prendre en main

1. [Démarrer](guide/start.md) : du premier lancement au premier atelier.
2. [Configurer GitHub](guide/github.md) : votre GitHub App et votre compte, une seule fois.
3. [Régler un dépôt](guide/repository.md) : l'accès de l'app et la clé de déploiement, par projet.

## Au quotidien

| Page | Sujet |
| --- | --- |
| [Environnements](guide/environments.md) | les machines, leurs rôles et leurs limites |
| [Ateliers](guide/workspaces.md) | une branche, son application lancée et son adresse |
| [Groupes](guide/groups.md) | les projets d'un même produit, et ce qu'ils partagent |
| [Tâches](guide/tasks.md) | confier un travail à un agent et le suivre |
| [Règles](guide/rules.md) | ce qui démarre tout seul |
| [Dépannage](guide/troubleshooting.md) | les messages, et quoi faire |
| [Glossaire](glossary.md) | environnement, projet, atelier |

## Référence

| Page | Sujet |
| --- | --- |
| [Installation et mises à jour](install.md) | les binaires d'un environnement |
| [Application de bureau](desktop.md) | ce que fait la fenêtre, comment la compiler |
| [Environnements et ateliers](environments.md) | `spillway env` et `spillway workspace` |
| [Créer et déployer un projet](projects.md) | `spillway github` et `spillway project` |
| [`spillway-env`](spillway-env.md) | ligne de commande, RPC, réglages, service de mise à jour |
| [`spillway-project`](spillway-project.md) | adopter Spillway dans un projet |
| [Orchestrateur](orchestrator.md) | tâches, revues, règles et publication |
| [Choix des modèles](model-routing.md) | la matrice des modèles, le choix, la revue |
| [Revue hebdomadaire](weekly-review.md) | collecter les journaux, planifier la revue |
| [`spillway-log`](spillway-log.md) | enregistrer les tentatives des agents |
| [GitHub en lecture seule pour les agents](agents-github-readonly.md) | le jeton des agents |

[Releases](releases.md) s'adresse à qui publie Spillway lui-même. Spillway est sous
[licence Apache 2.0](../../LICENSE).
<!-- translates: 87294366b0dc53020b6ee291b367d1204efd4c4f -->
