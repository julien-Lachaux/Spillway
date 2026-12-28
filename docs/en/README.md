# Spillway documentation

[Français](../fr/README.md)

Spillway sets up and drives development environments where AI agents work on your projects: one
isolated workspace per branch, tests sent to other machines, a model chosen for each task.

It is under development, and no release is published yet: until then, build the programs from the
sources ([desktop application](desktop.md#build-on-linux)). These pages describe what the code does
today. The interface of the application is in French; these pages quote its labels as they appear.

## Get started

1. [Getting started](guide/start.md): from the first launch to the first workspace.
2. [Set up GitHub](guide/github.md): your GitHub App and your account, once.
3. [Set up a repository](guide/repository.md): the app's access and the deploy key, per project.

## Day to day

| Page | About |
| --- | --- |
| [Environments](guide/environments.md) | the machines, their roles and limits |
| [Workspaces](guide/workspaces.md) | one branch, its running app and its address |
| [Groups](guide/groups.md) | the projects of one product, and what they share |
| [Tasks](guide/tasks.md) | giving work to an agent and following it |
| [Rules](guide/rules.md) | what starts by itself |
| [Troubleshooting](guide/troubleshooting.md) | the messages, and what to do |
| [Glossary](glossary.md) | environment, project, workspace |

## Reference

| Page | About |
| --- | --- |
| [Installing and updating](install.md) | the binaries of an environment |
| [Desktop application](desktop.md) | what the window does, building it |
| [Environments and workspaces](environments.md) | `spillway env` and `spillway workspace` |
| [Creating and deploying a project](projects.md) | `spillway github` and `spillway project` |
| [`spillway-env`](spillway-env.md) | command line, RPC, settings, update service |
| [`spillway-project`](spillway-project.md) | adopting Spillway in a project |
| [Orchestrator](orchestrator.md) | tasks, reviews, rules and publication |
| [Model routing](model-routing.md) | the model matrix, the pick, the review |
| [Weekly review](weekly-review.md) | collecting the journals, scheduling the review |
| [`spillway-log`](spillway-log.md) | recording agent attempts |
| [Read-only GitHub for agents](agents-github-readonly.md) | the agents' token |

[Releases](releases.md) is for whoever publishes Spillway itself. Spillway is under the
[Apache License 2.0](../../LICENSE).
