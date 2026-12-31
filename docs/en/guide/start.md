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
| GitHub | `curl`, and the system keychain ([on Linux](#the-keychain-on-linux), `secret-tool` and a keychain) |
| adopting Spillway in a repository | `git`, `spillway-project` |

To hold workspaces on this computer, it also needs `spillway-env`, set up as described in
[local environment](../spillway-env.md#local-environment).

### The keychain on Linux

`secret-tool` (package `libsecret` on Fedora, `libsecret-tools` on Debian and Ubuntu) only talks to a
keychain: a program that keeps the secrets of your session, through the Secret Service interface. GNOME
Keyring (`gnome-keyring`) is one; recent versions of KWallet, on KDE, are another. Without one, the link
with GitHub stops before any code is asked for.

The graphical login unlocks it. In a session opened another way, such as `machinectl shell` or SSH, it
stays locked. With GNOME Keyring, unlock it there with its password, or with a new one if this account
never had a keychain:

```bash
IFS= read -rsp 'Password: ' p; echo
printf '%s' "$p" | gnome-keyring-daemon --replace --unlock --components=secrets; unset p
```

## Create or link a project

A project is a GitHub repository with a `.spillway/` folder. In **Projets**, choose **Créer un
projet** or **Lier un dépôt existant**, then an environment with the `dev` role. Spillway then goes
through four steps:

1. **Adoption de Spillway**: it adds the `.spillway/` folder to the default branch, when it is
   missing.
2. **Clé de déploiement**: the environment makes a key, which you
   [add on GitHub](repository.md#add-the-deploy-key).
3. **Clonage sur l'environnement**.
4. **Premier atelier**: a first workspace. When you left its start command to decide later, the deployment
   ends without it: choose **Compléter la définition**, merge the pull request, then choose
   **Déployer sur un environnement** on the page of the project: the first workspace starts.

The project then goes to the orchestrator chosen in **Configuration > Orchestrateur**, this computer by
default. If this computer's does not run, choose **Démarrer l'orchestrateur et lui confier le projet**. If
something else prevents it, the deployment is still done: the application says why and offers **Confier à
nouveau à l'orchestrateur**. After you leave this screen, the page of the project shows
[what is missing](tasks.md#what-a-task-needs), with **Confier**.

A failed step can be retried alone: the steps already done are kept. A deployment that stopped is
listed in **Déploiements incomplets**, to be resumed or abandoned.

The adoption downloads the release of Spillway that the project pins, so it fails as long as no
release is published.

## Describe the project

For a new project, once the checks pass, **Décrire le projet** guides you to its definition,
`.spillway/project.toml`. Nothing is created on GitHub before the last step.

1. **Votre idée**: a few lines on what the project does, for whom, and what you already chose. They
   are committed in `.spillway/starting-prompt.md`: a line that looks like a secret blocks the next step.
2. **Prompt pour le modèle**: copy the prompt and your text, and give them to the model of your
   choice. Spillway calls no model here. For private code, choose a model that does not keep prompts.
3. **Réponse du modèle**: paste the answer. When it is not valid, copy the correction message, send
   it back to the model and paste its new answer.
4. **Points à décider**: answer what the model could not know, or decide it later. An answer to a
   question of the model is added at the end of your text. A command is written on one line and runs
   without a shell: `&&`, `|` or `$VAR` go in a script of the project.
5. **Agents déduits**: which agents are active and why, and the commands the project declares. None
   was run; the first run of each asks for your approval. **Créer le dépôt** creates it.

**Passer, je le ferai plus tard** creates the repository without a definition. **Quitter et reprendre
plus tard** keeps the brief on this computer; **Projets** lists it, to be resumed or abandoned.

The page of a project says when its definition is missing or has points left, and leads to the same
steps. The definition then changes by a pull request, which you review and merge.

## What comes next

To hand work to an agent, create a [task](tasks.md): it gets its own [workspace](workspaces.md), where a
single agent works at a time.
