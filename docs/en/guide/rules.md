# Rules

[Français](../../fr/guide/rules.md)

What starts by itself: an agent or a run, on an event.

## Where rules are written

A project defines its rules in `.spillway/rules.toml`, versioned with the code. An event is a push, an
opened pull request or a time of day. Only the version on the base branch counts. The format is in
[`spillway-project`](../spillway-project.md#rules).

The **Règles** screen shows them read-only: only their switches change here.

## Turn a rule on

**Turn none on where agents run without someone watching**: an agent could change which rules are
enabled.

A rule starts nothing until you turn it on, environment by environment:

- a rule that starts an agent is turned on for a `dev` environment of the project;
- a rule that starts a run is turned on for a runner that such an environment uses. Its command must
  first be [approved](workspaces.md#commands-to-approve).

What happened before you turn a rule on starts nothing.

## When a rule does not start

| What you see | Why |
| --- | --- |
| the agent is turned off in the project | a rule never turns an agent on: change the project's definition |
| Heure manquée | the orchestrator was not running at that time; it is not caught up |
| Pull request d'un fork | they are always skipped |
| Commande à approuver | the command, or a file it names, is not approved |

On this computer, rules only start while it is on. On a remote orchestrator, they start without it.
