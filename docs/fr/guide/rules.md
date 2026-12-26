# Règles

[English](../../en/guide/rules.md)

Ce qui démarre tout seul : un agent ou un run, sur un événement.

## Où les règles sont écrites

Un projet définit ses règles dans `.spillway/rules.toml`, versionné avec le code. Un événement est un
push, une pull request ouverte ou une heure du jour. Seule compte la version de la branche de base. Le
format est décrit dans [`spillway-project`](../spillway-project.md#règles).

L'écran **Règles** les montre en lecture seule : seuls leurs interrupteurs changent ici.

## Activer une règle

**N'en activez aucune là où des agents tournent sans surveillance** : un agent pourrait changer les
règles activées.

Une règle ne démarre rien tant que vous ne l'avez pas activée, environnement par environnement :

- une règle qui lance un agent s'active sur un environnement `dev` du projet ;
- une règle qui lance un run s'active sur un runner qu'utilise un tel environnement. Sa commande doit
  d'abord être [approuvée](workspaces.md#commandes-à-approuver).

Ce qui s'est passé avant l'activation d'une règle ne démarre rien.

## Quand une règle ne démarre pas

| Ce que vous voyez | Pourquoi |
| --- | --- |
| l'agent est désactivé dans le projet | une règle n'active jamais un agent : changez la définition du projet |
| Heure manquée | l'orchestrateur ne tournait pas à cette heure-là ; elle n'est pas rattrapée |
| Pull request d'un fork | elles sont toujours ignorées |
| Commande à approuver | la commande, ou un fichier qu'elle nomme, n'est pas approuvé |

Sur ce poste, les règles ne démarrent que s'il est allumé. Avec un orchestrateur distant, elles
démarrent sans lui.
<!-- translates: 1cce3b8362b578ffe8099aedf3cb1a3998688da2 -->
