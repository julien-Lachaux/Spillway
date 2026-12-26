# Démarrer

[English](../../en/guide/start.md)

Du premier lancement au premier atelier.

## Ce qu'il faut faire, dans l'ordre

1. Ajouter un [environnement](environments.md) : ce poste, ou un serveur joignable en SSH.
2. [Configurer GitHub](github.md) : créer votre app, puis lier votre compte.
3. Créer un projet, ou lier un dépôt existant.

L'application vous guide dans ces étapes à son premier lancement (**Premiers pas**). Chacune peut être
passée et reprise plus tard depuis **Aperçu**.

## Avant de commencer

L'application appelle des programmes de ce poste, qui doivent être dans son `PATH` :

| Pour | Programmes |
| --- | --- |
| un environnement distant | `ssh`, `ssh-keygen` |
| GitHub | `curl`, et le trousseau du système (`secret-tool` sous Linux) |
| adopter Spillway dans un dépôt | `git`, `spillway-project` |

Pour porter des ateliers sur ce poste, il lui faut aussi `spillway-env`, mis en place comme le décrit
[environnement local](../spillway-env.md#environnement-local).

## Créer ou lier un projet

Un projet est un dépôt GitHub avec un dossier `.spillway/`. Dans **Projets**, choisissez **Créer un
projet** ou **Lier un dépôt existant**, puis un environnement qui a le rôle `dev`. Spillway passe
ensuite par quatre étapes :

1. **Adoption de Spillway** : il ajoute le dossier `.spillway/` à la branche par défaut, s'il manque.
2. **Clé de déploiement** : l'environnement fabrique une clé, que vous
   [ajoutez sur GitHub](repository.md#ajouter-la-clé-de-déploiement).
3. **Clonage sur l'environnement**.
4. **Premier atelier**.

Une étape en échec se relance seule : les étapes terminées sont gardées. Un déploiement interrompu
apparaît dans **Déploiements incomplets**, où il se reprend ou s'abandonne.

L'adoption télécharge la release de Spillway que le projet épingle : elle échoue donc tant qu'aucune
release n'est publiée.

## Et ensuite

Créez un [atelier](workspaces.md) par branche ou par ticket. Un seul agent travaille dans un atelier à
la fois. Pour confier un travail à un agent, créez une [tâche](tasks.md).
<!-- translates: 75de14867adc25fadf09013df03d603c2a0d0c68 -->
