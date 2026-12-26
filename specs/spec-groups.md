# Groups of projects: description and shared context

Status: **implemented step by step** (this spec, then the commands, then the screen). It adds three
commands to contract 1 of `spillway-env`; adding commands does not raise the contract.

## Decisions it follows

- 2026-12-10, 2026-12-19: a **group** is an optional level above projects, one level only. It is the
  folder `<root>/<group>/`, marked by `.spillway-group` ([layout](spec-spillway-layout.md)).
- 2026-12-19: its **shared context** is optional: a Git repository cloned in `<group>/context/`,
  mounted read-only in the group's workspaces.
- 2026-12-26: the interface creates a group and changes its description and context. Renaming one
  is done outside the interface. Moving a project between groups stays `repo.move`, on the
  project page.

Everything below is an implementation choice, open to change.

## Where it is kept

In the marker file `<root>/<group>/.spillway-group` of each environment, as TOML:

```toml
description = "Public site and the API that serves it."
context = "https://github.com/acme/shop-context"
updated_at = "2027-01-04T09:30:00Z"
```

- An empty marker, as `repo.move` and the Bash tools make it, is a group with no description and no
  context. The Bash tools only test that the file exists.
- No new store: the group stays readable on the environment without the workstation, and the
  workstation keeps no copy other than its usual last known state.
- The file is in a folder agents can write: it is untrusted. It is read up to 16 KiB, through no
  symbolic link, and each value is checked again by the rules of `group.set`. A value that breaks
  them counts as absent, with a warning on stderr.

`updated_at` says when `group.set` last wrote the file. It is information only: nothing chooses a
value by its date, which whoever writes the file can forge.

Each environment has its own copy. The interface writes to every `dev` environment that answers; when
they differ the operator chooses (see "In the interface").

## Commands

Class: R read, O operator only (declared, as for `repo.*`).

| Command | Class | Arguments | Behaviour |
|---|---|---|---|
| `group.list` | R | | `groups[]`, sorted by name. No network call. |
| `group.set` | O | `name`, `description`, `context` (URL or null) | Creates the group or replaces both values. All three are required, so that nothing is erased by leaving it out. No network call. Idempotent. |
| `group.sync` | O | `name`, `context` (URL) | Clones the context, or brings it to the default branch of its remote. `context` is the repository the operator expects: refused (`invalid_request`) when the marker names another one. |

A group object: `name`, `description` (string, maybe empty), `context` (null, or the object below),
`projects[]` (`<group>/<project>`), `updated_at` (null for an empty marker).

A context object: `remote` (`<forge>/<owner>/<repo>`), `dir`, `cloned` (bool), `commit` (null
until cloned), `last_fetch` (null if never), `key.fingerprint` (null without a key).

`group.set` answers the group object plus `removed_key`: the fingerprint of the key of the former
context, to delete on the forge, or null. `group.sync` answers the group object.

On the command line:

```bash
spillway-env group list
spillway-env group set shop --description "Site and API" --context https://github.com/acme/shop-context
spillway-env group set shop --description "" --no-context
spillway-env group sync shop --context https://github.com/acme/shop-context
```

### Rules of `group.set`

- `name`: lowercase letters, digits and `-`, starting with a letter or a digit, 100 characters at
  most. A group that exists already keeps the name it has, under the wider rule of the layout.
- A name taken by a project at the root is refused (`invalid_request`), and so is a folder that is
  a symbolic link.
- `description`: one line, 500 characters at most, no control or direction-changing character.
- `context`: the URLs `repo.prepare` supports, without a user or a token.
- Changing or removing the context deletes its clone. Refused with `repo_in_use` while a project of
  the group has workspaces, which may mount it, and with `worktree_dirty` when the clone holds
  changes, commits or stashes missing from the remote. There is no `force`.
- The deploy key goes with the clone, unless a project or another group of the environment uses the
  same repository.

### Deploy key of the context

The same key as for a project, one per repository and environment, added by hand:

1. `group.set` records the repository.
2. `repo.prepare` with its URL makes the key.
3. The operator adds it on the forge **without** write access: nothing pushes from this clone.
4. `group.sync` clones.

`group.sync` fails with `deploy_key_rejected` when the key is absent or refused, and with
`invalid_request` when the group has no context.

### What `group.sync` does to an existing clone

`fetch`, then a reset to the default branch of the remote, even when its history was rewritten. It
never discards work: changes, commits or stashes that did not come from the remote are refused first,
with `worktree_dirty`. A folder at that place that is not this clone is refused with `clone_failed`.
Workspaces that mount the folder see the new files at once. Nothing synchronises on its own.

A `repo/` folder inside the context is not a project: `context` is skipped when projects are listed.

## In a workspace

Spillway does not start the containers: the project's `workspace.up` does. When the context is
cloned, that command and `workspace.down` receive `SPILLWAY_GROUP_CONTEXT`, the path of the folder,
to mount read-only:

```bash
podman run ... --volume "$SPILLWAY_GROUP_CONTEXT:/context:ro" ...
```

The variable is absent otherwise: outside a group, without a context, before the first
`group.sync`, or when the folder is a symbolic link.

The posture audit does not change ([container engine](spec-container-engine.md)): this one folder is
allowed read-only, a writable mount of it fails the workspace, and another group's context stays
refused like any Spillway folder.

## In the interface

- `groups` merges the groups of every environment with those only known by their projects. An empty
  marker says nothing, so it contradicts nothing.
- When every environment that says something says the same, those are the values of the group. An
  environment that has none is named as behind; saving the form again writes them everywhere.
- When they differ, no value is taken as the current one: the page shows each with the environments
  that hold it, the form cannot be saved until the operator has chosen one, and no context is
  synchronised meanwhile.
- `group_save` writes to every `dev` environment that answers, and says for each whether it is done
  and why not. An older `spillway-env` answers `unknown_command`: it is named as to be updated.
- A new group whose name is already taken is refused before anything is written.
- The form takes `owner/repository` on GitHub.

## Security

- A context is code from a repository, read by agents: whoever can write to it can influence every
  project of the group. It is treated as untrusted, and changes to it go through review there.
- An agent that runs without a container shares the account that owns the marker file, so it can
  change it. Two checks answer that: a value that differs from the other environments is never
  adopted without the operator's choice, and `group.sync` only clones the repository it is given.
  Where a single environment holds the group there is nothing to compare: the repository is shown
  before it is cloned, and a new one also needs a deploy key that only the operator can add.
- The read-only mount protects it from the containers. Agents that run without a container share the
  account that owns the folder: `group.sync` refuses a changed clone rather than hide it.
- The key of the context should be read-only on the forge.
- `group.set` and `group.sync` are in the call journal with the group name only, never the
  description nor the URL.

## Tests

- Unit: names, descriptions, marker file (empty, malformed, oversized, link), merge of several
  environments, one of them with a forged value and a date in the future.
- End to end, on the binary: creation, change, group without a context, key refused, clone, update,
  refusals, a marker changed to another repository, variable given to `workspace.up`, writable mount
  refused.
- End to end, on the view: creation, change, group without a context, one environment behind, environments
  that differ.

## Out of scope

- Renaming and deleting a group.
- The agent overlay shared by a group: applying it belongs to `spillway-project`.
- Synchronising the context automatically.
