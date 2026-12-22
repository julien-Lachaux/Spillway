# Task 1: versioned layout, migrations and updates for the VPS tooling

Area: `scripts/vps-dev-setup/`. Scope `vps`. Implementation by a rotation model, review by Claude
(see the area's `CLAUDE.md`). Tier: to be assigned by the operator. Task 2
(`spec-spillway-layout.md`) depends on this one: it ships the first real migration.

## Why

Operator's decision (2026-12-10): when the tooling changes the layout of a machine (where clones,
worktrees, documents or state live), a machine set up with the old layout must be migrated, never
left broken. The migration must be visible to the operator and confirmed by them, not hidden in an
install step and not triggered by whichever command an agent happens to run.

Today nothing records which layout a machine has, and updating means copying scripts by hand
(README, phase 5): easy to forget, and tools and layout drift apart.

## Design

- **Layout version.** One integer per machine in `/etc/spillway/layout-version` (root-owned:
  agents can read it, not change it). Version 1 is the layout of 2026-12-10 (`~/repos`,
  `~/worktrees`).
- **Migrations.** `migrations/NNNN-<name>.sh`, one per layout change, taking the machine from
  version `NNNN-1` to `NNNN`. Installed in `/usr/local/lib/spillway/migrations/`. `0001-baseline.sh`
  is a no-op that records version 1.
- **Guard.** Every `bin/` script that relies on the layout declares `LAYOUT_VERSION=<n>` and checks
  it first. Behind or ahead, it refuses with a clear message and a dedicated exit code. Agents
  report it to the operator; they never migrate.
- **`spillway-migrate`** (root only): shows the pending migrations and their plan, checks their
  preconditions, asks for confirmation, applies them in order, and keeps a journal.
- **`spillway-update`** (root only): installs a given version of the tooling (scripts, migrations,
  skills), then hands over to `spillway-migrate` when the operator is at a terminal.

So the sequence on an update is: install, then every layout command refuses until the operator
migrates. That is visible, and it enforces "install, then migrate".

## Migration contract

Each `migrations/NNNN-<name>.sh`:

- Header line `# requires: <command>...` listing the commands it needs beyond coreutils
  (e.g. `git python3`); `spillway-migrate` checks them before applying anything.
- Header line `# run-as: root` or `# run-as: agent`. `spillway-migrate` runs agent migrations
  with `runuser -u "$AGENT_USER"` and a clean environment (`HOME`, `PATH` forced), as
  `vps/podman-setup.sh` already does.
- Subcommands:
  - `plan`: prints every action it would take, one per line (`mv <src> <dst>`, `rewrite <file>`,
    `restart <slug>`...), changes nothing.
  - `check`: verifies the preconditions (for example, no session open in the folders it
    moves); exit 0 or a reason on stderr.
  - `apply`: does it, printing each action as it goes, in the same format as `plan`.
- Idempotent: `apply` on an already migrated machine does nothing and exits 0.
- **Self-contained and frozen.** A migration never calls the current `bin/` scripts for its logic
  (they will change; the migration must keep doing exactly what it did). Duplication with a `bin/`
  script is accepted. It may call standard tools and `git`.
- A bats test per migration, on a throwaway `HOME` with a fixture of the old layout. That
  includes re-running `apply` (no-op) and `check` refusing when a precondition fails.

## `bin/spillway-migrate.sh` (installed as `spillway-migrate`)

```bash
spillway-migrate status    # current version, expected version, pending migrations
spillway-migrate plan      # plan of every pending migration, nothing changed
spillway-migrate apply     # plan, checks, confirmation, apply, journal
spillway-migrate log       # journal
```

- Root only (`EUID` 0), `PATH` forced (area convention for root scripts).
- `check`: verifies, for every pending migration, the commands of its `# requires:` header
  (in the `PATH` the migration runs with) and then its own `check`. `apply` runs the same
  pre-flight before anything changes.
- The layout version is written atomically (temporary file in the same folder, then `mv`).
- `apply`: runs `check` of every pending migration first and stops before changing anything if
  one fails. It shows the full plan and asks `Apply N migration(s)? [y/N]`. It needs a TTY;
  there is no `--yes` (agents must not be able to run it unattended, and root is operator-only
  anyway). Then it applies them one at a time and writes the new version after **each** success,
  so a failure leaves the machine at the last good version with a clear message.
- Lock: `flock` on `/run/spillway/spillway-migrate.lock`. `/run/spillway` is created by root
  with mode 755; `spillway-migrate` refuses if it exists and is not root-owned or is
  group/other-writable (`/run/lock` is 1777, the agent could plant the lock there). Layout commands that find the lock held
  refuse ("migration in progress").
- Journal: `/var/log/spillway/migrations.log`, root-owned, append-only use. Per migration: start,
  every action line, end with the result, timestamp and the operator's `SUDO_USER`/`LOGNAME`.
  Action lines are kept machine-readable so an `undo` can be added later (not in this task).
- Expected version: the highest `NNNN` present in the installed migrations folder.

## `bin/spillway-update.sh` (installed as `spillway-update`)

```bash
spillway-update <archive.tar> --sha256 <hash>
```

- **Trust.** The tooling is installed as root but the agent can write to its own home, so
  root must never install from a folder the agent can change. The operator produces the archive
  on their workstation, from a ref they chose: `git archive <ref> scripts/vps-dev-setup`. They
  note its SHA-256, copy it to the VPS and pass the hash. `spillway-update` checks the hash
  before reading anything, then extracts into a fresh root-owned `mktemp -d`.
- Installs `bin/*.sh` in `/usr/local/bin/<name>` (mode 755, root), `migrations/` in
  `/usr/local/lib/spillway/migrations/` (replaced as a whole), and `skills/*` in the agent's
  `~/.claude/skills/` (as the agent). Records the archive hash and date in
  `/etc/spillway/tools-version`.
- If `/etc/spillway/layout-version` is missing, empty or not a number: write `1` when the machine already has agent
  projects (the 2026-12-10 layout), else the latest version (fresh machine, nothing to migrate).
- Ends with `spillway-migrate status`. If migrations are pending and stdin is a TTY, offers to
  run `spillway-migrate apply` right away; otherwise prints the command to run.
- Idempotent: the same archive twice changes nothing.

## Guard in the `bin/` scripts

- `repo-add`, `spillway-env` (and later `spillway-group`) get `LAYOUT_VERSION=<n>` and a
  `require_layout` call at the top of `main`. `spillway-git-identity` does not touch the layout
  and gets no guard.
- `require_layout` reads `/etc/spillway/layout-version` (path overridable for tests):
  - equal: continue;
  - lower: `layout v<x>, these tools expect v<n>: the operator must run 'spillway-migrate apply'`;
  - higher: `layout v<x> is newer than these tools (v<n>): the operator must run spillway-update`;
  - missing: `layout version unknown: the operator must run spillway-update`;
  - migration lock held: `migration in progress`.
  Exit code 3 in all these cases, so agents and scripts can tell it from other errors.
- Read-only subcommands (`spillway-env workspace ls`, `repo-add --list`) still run, with the warning on
  stderr: the operator must be able to look before migrating.
- A pure helper `compare_layout <current> <expected>` unit-tested in each script's bats file.
- A bats test checks that every guarded `bin/` script declares the same `LAYOUT_VERSION` and that
  it equals the highest migration number. This stops a release where one is bumped and not
  the other.

## Docs and rules

- `skills/spillway-workspace/SKILL.md`, Rules: "Exit code 3 / a message about the layout version means the
  machine needs an update or a migration: stop and report it to the operator. Never try to migrate,
  move folders or edit `/etc/spillway` yourself."
- `README.md`: phase 5 installs with `spillway-update` instead of the manual `install` lines. A
  new "Updating the tooling" section covers the archive, the hash, `spillway-update`, then
  `spillway-migrate`. Bootstrap of a new machine: `spillway-update` once.
- Area `CLAUDE.md`, Conventions: "Any change to where things live on the machine ships with a
  migration in `migrations/` and a bump of `LAYOUT_VERSION` in the guarded scripts, in the same
  change. A migration, once released, is never edited: fix forward with a new one."
- Layout table in the README: `migrations/` (installed in `/usr/local/lib/spillway/migrations`).

## Tests

Paths overridable by variables for tests (`SPILLWAY_ETC`, `SPILLWAY_MIGRATIONS_DIR`, `SPILLWAY_MIGRATE_LOG`,
`SPILLWAY_LOCK_DIR`, `SPILLWAY_FORCE_PATH`, `SPILLWAY_AGENT_PATH`, `SPILLWAY_AGENT_USER`, `SPILLWAY_AGENT_HOME`, and for
`spillway-update` `SPILLWAY_BIN_INSTALL_DIR`, `SPILLWAY_LIB_INSTALL_DIR`) **only** when `SPILLWAY_TEST_MODE=1`;
without it the root scripts use fixed root-owned defaults and ignore the environment.
`runuser` is stubbed and the TTY is simulated for the confirmation.

- `spillway-migrate`: status/plan with zero, one and two pending; `apply` order, version written
  after each step, stop on a failing `check` with nothing applied, stop on a failing `apply` at
  the last good version, refusal without TTY, refusal when not root (`SPILLWAY_ALLOW_NON_ROOT=1`, honored
  only with `SPILLWAY_TEST_MODE=1`; `SPILLWAY_ALLOW_ROOT` is the agent tools' opposite switch), lock held.
- `spillway-update`: wrong hash refused before extraction; install into throwaway prefixes;
  initial version 1 vs latest; idempotent.
- Guard: each case of `require_layout`, exit code 3, read-only subcommands still answer.
- Consistency test on `LAYOUT_VERSION` above.
- `0001-baseline.sh`: plan empty, apply idempotent.

## Done when

- `shellcheck -S warning scripts/vps-dev-setup/*/*.sh` and `bats scripts/vps-dev-setup/tests/`
  pass.
- On the VPS: `spillway-update` installs the tooling from an archive, writes `layout-version`
  = 1, `spillway-migrate status` says "up to date", `spillway-env workspace ls` and `verify-workspaces.sh` work
  as before.

## Out of scope

- `undo` of a migration (the journal format must allow it later).
- Several machines: each machine keeps its own version; nothing central.
- Automatic updates: an update is always started by the operator.
- Moving this into the socle (`spillway update`, `spillway migrate`): same design, later.
