# Getting started

[Français](../../fr/guide/start.md)

From the first launch to the first workspace.

## What to do, in order

1. Add an [environment](environments.md): this computer, or a server you reach over SSH.
2. [Set up GitHub](github.md): create your app, then link your account.
3. Create a project, or link an existing repository.

The application guides you through these steps at its first launch (**Premiers pas**). Each one can
be skipped and resumed later from **Aperçu**.

## Before you start

The application calls programs of this computer, which must be on its `PATH`:

| For | Programs |
| --- | --- |
| a remote environment | `ssh`, `ssh-keygen` |
| GitHub | `curl`, and the system keychain (`secret-tool` on Linux) |
| adopting Spillway in a repository | `git`, `spillway-project` |

To hold workspaces on this computer, it also needs `spillway-env`, set up as described in
[local environment](../spillway-env.md#local-environment).

## Create or link a project

A project is a GitHub repository with a `.spillway/` folder. In **Projets**, choose **Créer un
projet** or **Lier un dépôt existant**, then an environment with the `dev` role. Spillway then goes
through four steps:

1. **Adoption de Spillway**: it adds the `.spillway/` folder to the default branch, when it is
   missing.
2. **Clé de déploiement**: the environment makes a key, which you
   [add on GitHub](repository.md#add-the-deploy-key).
3. **Clonage sur l'environnement**.
4. **Premier atelier**: a first workspace.

A failed step can be retried alone: the steps already done are kept. A deployment that stopped is
listed in **Déploiements incomplets**, to be resumed or abandoned.

The adoption downloads the release of Spillway that the project pins, so it fails as long as no
release is published.

## What comes next

Create one [workspace](workspaces.md) per branch or ticket. A single agent works in a workspace at
a time. To hand work to an agent, create a [task](tasks.md).
