# Workspaces

[Français](../../fr/guide/workspaces.md)

A branch, its running app and its address. The French interface calls a workspace "atelier".

## Where to see them

The page of a project lists its workspaces, with their state and their address. The page of an
environment lists those it holds.

## Create a workspace

A [task](tasks.md) creates its own workspace, on its own branch. To work on a branch yourself, create one
from a terminal, on the environment:

```sh
spillway-env workspace up <project> <branch>
```

Spillway prepares the working folder, runs the project's start command and waits for the address to answer.
This can take several minutes.

A project that declares no start command gets a working folder only, without an address.

## Commands to approve

The start and stop commands come from the repository, so an environment runs them only once you have
approved them there. **Commandes à approuver** lists what waits; open it from **À traiter** or from the page
of a workspace. It shows each command, the files it covers, and what changed since your last approval.

Read the commands and the files, then approve one command or all of them. Your approval covers the exact
command and the content of the files it names. If one of them changes, the command no longer runs until
you approve it again. A file that a command reads without naming it must be listed by the project:
[what an approval covers](../spillway-env.md#approval-of-project-commands).

On a remote environment, the application asks for the passphrase of your operator key, once per batch:
[the operator key](../desktop.md#approving-commands). On this computer, no key is asked, so an approval
does not stop an agent that runs under your account.

## Start it again

**Redémarrer**, on the page of the workspace, runs its start command again: for example after a change
by hand, when the application only reads its files at its start. The address may stop answering
meanwhile. Your files do not change.

## When the start fails

The page of the workspace opens on **Journaux**. Fix the cause, then choose **Relancer le démarrage**.
A stopped or failed workspace counts toward the limit until it is deleted.

## Delete a workspace

**Supprimer** asks for a long press, then a confirmation; with the keyboard, hold Enter or Space.
The app, its volumes and the working folder are removed. The branch stays.

Spillway refuses while there is uncommitted work, or while an agent is at work. Commit in the
workspace, or stop the agent's task, then try again.

**Supprimer les ateliers fusionnés**, on the page of a project and of an environment, removes at once
those whose pull request is merged. The question lists them. Spillway then asks GitHub and the environment
again: a workspace that has uncommitted work, or whose last commit is not the one that was merged, stays,
and the page says why. The button is there only when GitHub is linked and answers.

**Restes sans application**, on the page of the environment, lists what no longer has a
workspace: a working folder, an address.
