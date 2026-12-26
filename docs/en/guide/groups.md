# Groups

[Français](../../fr/guide/groups.md)

A group holds the projects (repositories) of one product, for example a site, its API and a library.
It is optional, and has one level: a group contains projects, never other groups.

## Create a group

In **Groupes**, choose **Nouveau groupe**, then give a name, a description and, if you want one, a
shared context. The group is saved on every environment with the `dev` role. One that does not answer is
shown as **Absent** on the page of the group: choose **Modifier** and save again once it is back.

The name cannot be changed from the application, because the folders of the projects carry it.

## Move a project into a group

On the page of the project, choose **Changer** beside its group. The clone moves on every environment, so
this is refused while the project has workspaces, while an orchestrator manages it, or while an
environment does not answer. Its commands are then [to be approved again](workspaces.md#commands-to-approve).

## Shared context

The shared context is a GitHub repository for what the projects have in common: decisions, contracts
between repositories, instructions for the agents. Spillway clones it in the folder of the group. The
start command of each project can mount it read-only in its workspaces
([how](../spillway-env.md#workspaces)).

1. On the page of the group, choose **Cloner** for an environment.
2. If GitHub refuses, the application shows a deploy key. Add it to the repository of the context
   **without** write access, then choose **Clé ajoutée, cloner**.
3. Choose **Mettre à jour** to fetch later changes: nothing does it by itself.

Whoever can write to this repository influences every project of the group: review its changes.

## When environments differ

**Différent selon les environnements** means that they do not hold the same description or context.
Nothing is synchronised until you choose **Choisir la bonne version**. If you did not cause the
difference, find out who changed the file of the group: agents can write to it.

Changing the context deletes its former clone. This is refused while the group has workspaces, or when
the clone holds work missing from its repository.
