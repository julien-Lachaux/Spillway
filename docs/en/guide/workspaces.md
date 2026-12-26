# Workspaces

[Français](../../fr/guide/workspaces.md)

A branch, its running app and its address. The French interface calls a workspace "atelier".

## Create a workspace

Choose **Nouvel atelier** (key `n`), then a project, a branch and an environment. Spillway prepares
the working folder, runs the project's start command and waits for the address to answer. This can
take several minutes.

A project that declares no start command gets a working folder only, without an address.

## Commands to approve

The start and stop commands come from the repository, so an environment runs them only once you have
approved them there. On that environment, the first command shows them, the second approves them:

```bash
spillway-env project approve <project> --actor operator
spillway-env project approve <project> --actor operator --fingerprint <fingerprint>
```

Read the commands and the files before you approve. Your approval covers the exact command and the
content of the files it names. If one of them changes, the command no longer runs until you approve
it again. A file that a command reads without naming it must be listed by the project:
[what an approval covers](../spillway-env.md#approval-of-project-commands).

## When the start fails

The page of the workspace opens on **Journaux**. Fix the cause, then choose **Relancer le démarrage**.
A stopped or failed workspace counts toward the limit until it is deleted.

## Delete a workspace

**Supprimer** asks for a long press, then a confirmation; with the keyboard, hold Enter or Space.
The app, its volumes and the working folder are removed. The branch stays.

Spillway refuses while there is uncommitted work, or while an agent is at work. Commit in the
workspace, or stop the agent's task, then try again.

**Restes sans application** lists what no longer has a workspace: a working folder, an address.
