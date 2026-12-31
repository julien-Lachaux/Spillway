# Tasks

[Français](../../fr/guide/tasks.md)

A task hands work to an agent, on its own branch and workspace.

## What a task needs

**Nouvelle tâche** and the page of the project list what is missing, each with what does it:

- an orchestrator that runs and manages the project: **Démarrer** for the one of this computer, then
  **Confier** to give it the project;
- an environment of the project with the `dev` role, a free place and a configured
  [provider](../spillway-env.md#agents);
- a project whose agents may run there: a new project is in the Standard mode, and its first task waits for
  you until you [trust its repository or change the mode](repository.md#change-the-mode-of-the-agents);
- the [model matrix](../model-routing.md), which says which models each level may use;
- what runs the tests, only when the project declares some: a runner, or on this computer without one,
  [a container](../spillway-env.md#the-tests-without-a-runner), with an image that the project declares. Without
  either, its tasks wait before the review.

A task of the highest level never runs in the Standard mode on a shared machine, which this computer is,
even for a trusted repository: use the Sandbox or the Conteneur mode.

The orchestrator of this computer runs as long as Spillway is open, its window reduced included. It stops
when you quit Spillway, or with **Arrêter** in **Orchestrateur**, and it is not started again by itself.
If a task is under way when you quit, even one whose agent has not started yet, Spillway asks whether to let
it finish or to stop it: it then goes on at the next start. With **Arrêter**, the agents at work end their
session, and their work is taken up at the next start. An orchestrator that you
started in a terminal or as a service is shown too, and is stopped where you started it.

**Stay there while tasks run.** Until approvals belong to an account that agents cannot use, an agent
could forge one.

## Create a task

Choose **Nouvelle tâche** (key `t`). Describe the expected result, the constraints and the tests to
write. The level, from 1 to 5, sets the possible models. The highest one waits for your approval,
unless the matrix exempts the project or the agent.

## Follow it

1. The agent works in its workspace.
2. The project's tests run, if it declares any.
3. Two other agents review the code, then the security.
4. The accepted work waits to be [published](../orchestrator.md#publication) from this computer.

After two failures (red tests, refused review), the task moves up a level. It never moves down.

| The task waits for | What to do |
| --- | --- |
| validation de l'opérateur | approve the highest level with **Valider le niveau 5**, or choose **Passer au niveau 4**; a remote orchestrator asks for your operator key |
| aucun environnement, limite atteinte | free a place, or raise the limit |
| aucun modèle | wait for the quotas, or complete the matrix |
| une décision de l'opérateur | read the log of the task: something was refused |
| environnement injoignable | bring the machine back; the task is not started elsewhere |
| la publication | choose **Publier…**, check the summary, then **Publier** |

## Publish

**Publier** sends the reviewed commit to GitHub from this computer and opens a pull request. Spillway
never merges it: review it and merge it on GitHub.

| The page says | What to do |
| --- | --- |
| La branche a changé depuis la relecture | **Demander une nouvelle relecture** |
| Le contrôle avant envoi du dépôt a échoué | correct it in the workspace, then ask for a new review |
| Le contrôle avant envoi n'a pas pu tourner | read the detail: this computer could not install the version of Spillway the project uses. Then **Réessayer** |
| Un autre commit a été relu | **Relire le récapitulatif**, then publish |
| La clé SSH de ce poste est protégée | **Saisir la phrase secrète**: it stays in memory until the application closes |
| GitHub est injoignable | **Réessayer** later |
| Votre app n'a pas la permission | [correct the app](github.md), then **Réessayer** |
| Pull request fermée sans fusion | reopen it on GitHub, or **Marquer comme terminée** |

## Stop or retry

**Arrêter la tâche** ends the agent's session and keeps the workspace. **Relancer la tâche** makes a
new attempt.

## Model providers

A provider goes through three states, which "Configuration > Fournisseurs de modèles" shows:

- **installed**: its program is on the environment;
- **connected**: its test command answers, so the account or the key of the tool is accepted;
- **declared to Spillway**: it is in the environment's `providers.toml`, with the command to run. Only a
  declared provider gets tasks. Logging in to a tool in a terminal does not declare it.

The page lists the declared ones, and the known tools it finds that are not declared. "Ajouter un fournisseur"
starts from a known tool (Claude Code, OpenCode with NVIDIA or with Gemini) or from any other command. These
starting points are only in the window: Spillway's programs name no tool.

- **Before anything is written**, the command, the test and the exact lines of the file are shown.
- **What the agent may do** in standard mode, where nothing isolates it from the account:
  - Claude Code gets a limited command: it reads and edits the files of the workspace, reads Git's history, and
    runs `git add` and `git commit`. Anything else is refused, the project's tests included: Spillway runs them
    after the agent. This avoids mistakes, it is not a wall: a commit runs the Git hooks of the project. Every
    role has the same command, so a reviewer could change a file too.
  - OpenCode runs any command without asking (`--auto`). It has no option to limit it, only its own
    configuration file, which the file of a project can loosen.
  - To give more, change the command. The window warns when the agent can run anything. A
    [sandbox or a container](../projects.md#agent-mode) limits any tool, and the agent is free inside it.
- **The name** of the provider is the one of [`routing.toml`](../model-routing.md#the-file). The page warns
  about a model whose provider is declared nowhere, and about a provider without a model.
- **The key** is only for agents in a sandbox or a container. On the workstation, the window sends it
  to `spillway-env`, which writes it to a file that the account alone can read. The agent receives it in the
  variable you name, so it can read it: use a limited key that you can revoke. In standard mode, the tool
  uses its own login.
- **On a remote environment**, the file is root's. The window gives the lines to paste and the command that
  saves the key, then checks the result. It never asks for the key.

The test runs outside the sandbox: it does not prove that the tool works in it.
