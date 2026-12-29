# Spec: `spillway-project`, the base of Spillway in each project

Date: 2026-12-21. Requested by the operator (card "End of the Git submodule"). Area: the Rust
workspace, crate `crates/spillway-project/` (binary) plus shared helpers in
`crates/spillway-common/`. Scope `project`. Implementation with Anthropic models by default
(Spillway rule since 2026-12-19); tier to be assigned by the operator.

This spec settles how the base reaches a project and how it is checked. It does **not** settle
the points listed in "Open questions": they are listed with their options for the operator.

## Operator decision of 2026-12-23: the pre-push hook runs from outside the work tree

`core.hooksPath` no longer names a folder of the work tree, where checking out a branch changes
what runs. `init`, `sync` and `upgrade` write the embedded hook into
`<git-common-dir>/spillway-hooks/`, shared by every work tree of the clone, and set
`core.hooksPath` to its absolute path. The managed file `.spillway/hooks/pre-push` stays
committed (review, drift check) and is never executed. Four guards:

1. A clone still set to the former value `.spillway/hooks` is moved to the new folder by `sync`
   and `upgrade`. Any other `core.hooksPath`, and clones with their own hooks, are left alone.
2. The installed hook warns when a pushed commit holds a different `.spillway/hooks/pre-push`
   (compared, never executed) and says to run `spillway-project sync`.
3. A pushed commit with no `.spillway/lock.toml` is not checked, and the hook says so on stderr.
   CI remains the net.
4. `check` on a work tree reports a `core.hooksPath` that names a missing folder (a moved
   clone). `check --rev` and CI results do not change.

A clone that relies on Spillway's hook (`core.hooksPath` is the former value or Spillway's own
folder) makes `sync` and `upgrade` fail with `hook_not_installed` when the hook cannot be
installed; what they did to the project stays. A project with its own hook manager, its own
`core.hooksPath` or its own hooks only gets a warning, as does a clone where nothing is set.

Writes into the Git directory refuse symbolic links. What is lost: hooks a project added in
`.spillway/hooks` no longer run, and hook managers that read versioned files are not protected.
Nothing syncs by itself.

## Operator decisions of 2026-12-22

- `init --version latest` and `upgrade --to latest` resolve, at run time, to the newest stable
  release (drafts and pre-releases excluded). The lock always records the exact number. `latest`
  is the only alias: `stable`, `lts` and ranges are refused. This replaces "no `latest`" on the
  command line; a lock still never holds `latest`.
- Cache: per user on the workstation; on runners a root-owned system cache, looked up first.
  Cleanup is a manual prune command only. Closes Q2.
- Q3 is still open: the managed set embedded today is made of marked placeholders (plus the
  pre-push hook). The brief prompt is **not** a managed file.
- 2026-12-23: the agent definitions and instructions are written, and the overlay (Q5) is the
  one of `spec-agent-catalogue.md`. The rest of Q3 is still open.

## Why

Until 2026-12-09 the base was a Git submodule in each project. It is gone (friction with
worktrees, CI and public repositories; Claude Code reads `.claude/` at the project root).
Decisions that this spec implements and does not reopen:

- **2026-12-09.** A fourth binary, `spillway-project`, distributes the base. Commands `init`,
  `sync`, `check`, `upgrade`. A thin global launcher; a version pinned per project in a lock
  file; the base files copied into the project ("managed files"). Never "latest"; checksum
  verified.
- **2026-12-11.** Spillway carries the method, the project carries the technology. Managed
  files are **limited to the method**: agent instructions and agent definitions, `.claude/`,
  the `spillway-project check` hook, the project-definition schema and the brief prompt (the
  prompt was taken out of this list on 2026-12-22, see below). No
  lints, no business CI. The project definition (JSON Schema, `schema_version`) is a separate
  file from the lock: the lock is machine-managed, the definition is written by a person or a
  model and reviewed. `upgrade` migrates the definition when the schema changes. A project may
  add an overlay on top of the provided agents without modifying them. An update is always an
  explicit gesture, visible in review.
- **2026-12-22.** The brief prompt is **not** a managed file: `spillway-project brief prompt`
  generates it on demand from the schema of the pinned version (`spec-project-brief.md`).
- **2026-12-21, corrected by the operator the same day.** `check` runs in the **pre-push** hook
  and in CI, not at pre-commit. **Pushes are made from the workstation (`sensei`) only**, and
  the **pre-push hooks run first as a run on a runner** (operator decision, 2026-12-21, later
  the same day): `dev` environments never push. So `spillway-project` is installed on the
  workstation (`init`, `sync`, `upgrade`, and the hook that hands the pre-push run over) and on
  `runner` environments (where `check` actually runs), at the version pinned by each project
  (several versions may coexist on one machine). `init`, `sync` and `upgrade` stay operator
  gestures on the workstation.
  Each machine only has the binaries of its roles.
- Projects are in any language. Nothing here depends on a project's technology: no language
  runtime, no package manager, no specific hook manager.

## Terms

| Term | Meaning here |
| --- | --- |
| Lock | The machine-managed file that pins the version and records the managed files: **`.spillway/lock.toml`** (operator decision, 2026-12-21); written `<lock>` below. |
| Definition | The project-definition file in `.spillway/`, specified in `specs/spec-project-definition.md`. |
| Managed file | A file of the base copied into the project and listed, with its hash, in the lock. |
| Overlay | The project's own additions on top of the provided agents. Never a managed file. |
| Cache | Where the pinned versions of the binary are kept on a machine, written `<cache>` below: `$XDG_CACHE_HOME/spillway/project/` (`%LOCALAPPDATA%` on Windows), and on runners `/var/cache/spillway/project/`, owned by root and looked up first. |
| Launcher | The `spillway-project` found on `PATH`. It hands over to the pinned version. |

## Design

### One binary, launcher mode

There is no fifth binary. The `spillway-project` on `PATH` is a normal release of the binary.
On every call it:

1. Finds the project root: the top level of the Git work tree containing the current folder
   (or `--project-dir <path>`), and reads `<lock>` there. Without a lock, only `init`,
   `version` and `--help` run; anything else fails with `lock_missing`.
2. Reads the **frozen part** of the lock: `lock_format` and `version`. Every version of the
   binary can read these two fields, if only to refuse.
3. If `version` is its own version, runs the command itself. Otherwise it looks the pinned
   version up in `<cache>`, checks the cached binary's SHA-256 against the lock (every time, not
   only at download), and executes it with the same arguments and
   `SPILLWAY_PROJECT_DISPATCHED=<version>` set. A binary started with that variable never
   dispatches again (no loop).
4. If the pinned version is missing from the cache: `check` fails at once with
   `version_not_installed` (exit 4) and never touches the network; the other commands fetch it
   (see "Fetching a version").

The launcher logic is therefore present in every version. Its contract is frozen: the two lock
fields above, the dispatch variable, the cache layout, and the exit code 4 for a missing or
corrupt version. Changing any of them would break older launchers and is not allowed.

### The lock

Machine-written only; never edited by hand. It holds:

| Field | Content |
| --- | --- |
| `lock_format` | Integer, frozen field. Raised only on a breaking change of the lock itself. |
| `version` | Exact semver of Spillway (`0.4.0`), frozen field. Never a range, never `latest`. |
| Binary checksums | SHA-256 of the release binary **for every target published by that release**, so a Windows workstation and a Linux CI job both verify. Taken from the release's checksum file at `init` or `upgrade`. |
| Managed files | One entry per file: path relative to the project root, SHA-256 of its normalised content (see "Hashing"), and its kind (`agent-instructions`, `agent-definition`, `claude-config`, `hook`, `schema`). Sorted by path. |

It does not hold: the definition (separate file, decided), the definition's path (fixed by
`specs/spec-project-definition.md`), any secret, any URL, any command. Writing is
deterministic (same input, same bytes) so that a no-op `sync` leaves Git clean and an
`upgrade` diff only shows what changed.

### Managed files

- **Source.** Each release embeds its own managed set in the binary. `sync` and `upgrade` copy
  from the binary, so the checksum of the binary covers the files too and `sync` needs no
  network once the version is cached.
- **Restricted to the method** (decided): agent instructions, agent definitions, Spillway's
  files under `.spillway/` (under `.claude/` too until 2026-12-28), the hook script, the definition JSON Schema. No
  lints, no formatter configuration, no business CI, nothing tied to a language. The detailed
  list is open (Q3).
- **Ownership is by listing.** A file is managed if and only if the lock lists it. Every other
  file, including other files under `.claude/` and `.spillway/`, belongs to the project and is
  never read, written or deleted by `sync` or `upgrade`.
- **Never edited by hand.** A local change is drift: `check` reports it, `sync` restores it.
  Customisation goes in the overlay (mechanism open, Q5).
- **Hashing.** All managed files are UTF-8 text. The hash is SHA-256 of the content with `CRLF`
  normalised to `LF`, so a Windows checkout with `core.autocrlf` does not break `check`. File
  mode is not hashed; the hook's executable bit is set by `init`/`sync` and recorded by Git.

### The project definition

It lives in `.spillway/`, under the name and in the format fixed by
`specs/spec-project-definition.md` (being written in parallel). This spec does not define its
fields. What `spillway-project` does with it:

- `check` validates it against the JSON Schema **of the pinned version** (the managed copy of
  the schema), then runs the semantic checks that need neither the network nor running
  anything (list in the definition spec).
- `upgrade` migrates it from its `schema_version` to the target version's, step by step.
- `init` does not write it: the brief produces it (another card). Until it exists, `check`
  fails with `definition_missing` and says how to produce it.

### The hook

- A managed POSIX `sh` script, committed as `.spillway/hooks/pre-push` and run from
  `<git-common-dir>/spillway-hooks/pre-push` (decision of 2026-12-23). It reads the ref lines Git gives a
  pre-push hook on stdin and, for each ref that is not a deletion, has
  `spillway-project check --rev <local-sha>` run **as a run on the project's runner**, through
  the runner queue's client (runq, its own spec), and fails the push if the run fails. The hook
  itself holds no other logic and no secret; the queue client is what reaches the runner.
  **No runner answering** (runq exit 69): the hook **waits for the runner**, retrying **every
  30 s for at most 1 h**, printing what it waits for and how to stop (Ctrl-C aborts the push,
  exit 130); it never falls back to a local `check` (operator decision, 2026-12-21). After 1 h
  the push fails with a message naming the runner; the operator retries it by hand from the
  interface or the CLI. A commit without `.spillway/lock.toml` is not checked (said on
  stderr). The workstation may itself
  carry the `runner` role (`sensei` may cumulate any role, same decision): then the pre-push run
  executes there like on any runner.
- **What is checked is what is pushed.** With `--rev <commit>`, `check` reads the lock, the
  managed files and the definition from that commit's tree (Git objects), not from the working
  tree: an uncommitted fix cannot make a bad push pass, and uncommitted noise cannot block a good
  one. Without `--rev` (CI, manual run), it checks the working tree.
- **Clones that already have hooks** in Git's own hooks folder are left alone too, with a
  warning: setting `core.hooksPath` would switch those hooks off.
- **Projects without a hook manager:** `init`, `sync` and `upgrade` write the hook into the
  clone's common Git directory and point the clone at it (local config, absolute path) only if
  `core.hooksPath` is unset or holds a value Spillway wrote: the installed folder, the former
  `.spillway/hooks`, or the `spillway-hooks` folder of a clone since moved (a missing folder of
  that name). Otherwise they print what to do, write nothing there and leave Git config alone.
  There is one installed hook per clone: it is the one of the last `init`, `sync` or `upgrade`.
- **Projects with a hook manager**, in any language: they do not use the managed hook; they add
  one pre-push step that runs `spillway-project check` (with `--rev` when the manager passes
  the pushed commits) from the project root. Any hook manager able to run a command works.
  `docs/` gives the generic recipe; `check` behaves the same whatever started it.
- **CI.** The project's CI runs `spillway-project check` on its checkout, at the pinned version,
  so a push made without the hook (`--no-verify`, another machine) is still caught. The CI step
  is documented as a generic recipe; it is the project's own CI, not a managed file.
- **Where it must be installed.** On the workstation, which pushes and starts the pre-push
  run, and on `runner` environments, which execute it. In CI, fetched at the pinned version and
  checked against the lock. Not needed on `dev` environments, which never push.
- How a fresh clone gets the hook (Q6) is open.

### Fetching a version

Only `init`, `sync`, `upgrade` and `fetch` may reach the network, and only when the version they need is
not in the cache.

- Source: the GitHub releases of the Spillway repository, URL compiled into the binary and never
  overridden. The download is done by the system's `curl` (HTTPS only, `.curlrc` ignored), which
  tests replace on `PATH`. The asset `spillway-project` is `x86_64-unknown-linux-gnu`; other targets are `spillway-project-<target>`.
- `init --version X` and `upgrade --to X`: download the release's checksum file, check its
  signature when the release publishes one (see the publication card), take the hashes for
  every target, download the binary for this machine, check it, install it in the cache.
- Later fetches (another machine, same lock): the hash in the lock is the reference. A binary
  that does not match is deleted and refused (`binary_checksum_mismatch`, exit 4).
- With a release key on the machine, every fetch, and every start from the user's cache, also
  requires the signed checksum list of that version to give that hash
  (`release_signature_invalid`, exit 4). The list and its signature are kept beside the binary.
- Cache install is atomic (download to a temporary file in `<cache>`, check, rename) and
  guarded by a lock file, so two concurrent calls on one machine do not corrupt it.
- Honours `HTTPS_PROXY`; fixed timeouts; one clear error (`network_error`, exit 4) naming the
  version and the release server.

## Commands

All commands: human output by default, `--json` for programs, `--project-dir <path>`,
`--quiet`, `--help`. Never interactive: no prompt, no TTY needed. Results on stdout,
diagnostics and progress on stderr. They never commit, push or stage anything.

```bash
spillway-project init --version <x.y.z|latest>   # workstation: adopt Spillway in a project
spillway-project sync                     # restore the managed files of the pinned version
spillway-project check [--rev <commit>]   # offline, read-only; the pre-push and CI check
spillway-project upgrade --to <x.y.z|latest>     # workstation: move to another version
spillway-project prune                    # remove old versions from the user cache
spillway-project version                  # frozen one-line JSON, no project needed
```

### `init --version <x.y.z|latest>`

- `--version <x.y.z|latest>` is required; there is no default (exit 2 without it, the message
  shows the launcher's own version as an example).
- Refuses if `<lock>` already exists (`already_initialised`), if a managed path already exists
  with other content (`path_conflict`, every conflict listed), or if the project still has the
  Spillway submodule (`submodule_present`, see "Leaving the submodule").
- Fetches and checks the version, writes the managed files, the hook and `<lock>`, installs the
  hook when allowed (above). Prints the created files and the next steps: produce the
  definition (brief), review, commit.

### `sync`

- Rewrites every managed file of the **pinned** version whose content differs or is missing,
  and fixes the lock's managed-file entries if they disagree with the pinned version's set.
  Never changes `version`. Never touches files the lock does not list.
- Prints one line per file restored. Exit 0 also when there was nothing to do.
- Meant for: a managed file edited by mistake, a merge conflict in a managed file or in the
  lock, a fresh clone whose hook must be installed.

### `check`

Read-only, offline, never runs project commands. With `--rev <commit>` it reads every file
below from that commit's tree instead of the working tree (see "The hook"). It checks, in this
order, and reports
**every** problem found (it does not stop at the first one, except when the next checks cannot
run):

1. `<lock>` exists, parses, `lock_format` is supported.
2. The pinned version is in the cache and its hash matches (done by the launcher).
3. The lock's managed-file list equals the pinned version's embedded set (catches a hand-edited
   lock).
4. Each managed file exists and its hash matches.
5. The definition exists, its `schema_version` is the pinned version's, and it is valid
   against the schema; then the semantic checks.
6. Without `--rev` only: `core.hooksPath`, when set, names something that exists. Otherwise a
   warning, `hooks_path_missing`, which does not change the exit status.

Exit status (stable; documented in `--help`):

| Exit | Meaning | Codes |
| --- | --- | --- |
| 0 | Everything matches. | |
| 1 | The project has problems the project can fix (push-blocking). | `lock_missing`, `lock_invalid`, `lock_mismatch`, `managed_file_missing`, `managed_file_modified`, `definition_missing`, `definition_invalid`, `definition_outdated` |
| 2 | Usage error. | `invalid_usage` |
| 3 | Version incompatibility: the files are newer than the binary can read. | `lock_format_unsupported`, `definition_schema_newer` |
| 4 | The machine, not the project, is at fault: it should be reported, not "fixed" in the push. | `version_not_installed`, `binary_checksum_mismatch`, `io_error`, `network_error` (other commands only), `release_signature_invalid`, `hook_not_installed` (`sync`, `upgrade`) |

Codes 3 and 4 line up with `spillway-env` (3 = incompatible) and leave the infrastructure
failures distinguishable in a hook or in CI. `255` and values above 125 are never used. `internal`
(a bug) exits 1 with the code `internal`.

Human output, one problem per line, sorted by path, plain words first:

```
error: .spillway/agents/fixer.md: managed_file_modified: differs from Spillway 0.4.0. Run 'spillway-project sync' and put project changes in the overlay.
error: .spillway/<definition>: definition_invalid: /tests/command must be an array of strings.
check failed: 2 problems (spillway-project 0.4.0).
```

`--json`: one JSON object on stdout, same envelope as `spillway-env` (contract 1 of this binary):
`{"ok":false,"contract":1,"error":{"code":"check_failed","message":"...","details":{"version":"0.4.0","problems":[{"code":"managed_file_modified","path":"...","message":"...","fix":"spillway-project sync"}]}}}`;
any other command that fails has its problems in `details` too, with their paths and fixes;
on success `{"ok":true,"contract":1,"data":{"version":"0.4.0","managed_files":12}}`. Same exit
statuses as above. Messages are English and may change; `code` values are stable.

### `upgrade --to <x.y.z|latest>`

- `--to <x.y.z|latest>` is required. `upgrade --list` may show the published versions (network,
  information only, changes nothing).
- Refuses a downgrade (`downgrade_refused`): definition migrations only go forward; to go back,
  revert the upgrade commit.
- Refuses if `check` finds drift (`managed_file_modified`...) or if the lock, the managed files
  or the definition have uncommitted changes: the upgrade diff must contain only the upgrade.
- Then: fetch and check the target; compute the new managed set (added, changed, removed);
  migrate the definition through each schema step; write everything (temporary files, then
  renames; on failure restore the previous state and exit non-zero); write `<lock>` last.
- Prints a review summary: `0.4.0 -> 0.5.0`, files added, changed and removed, definition
  migrated from schema n to m, and any value a migration set to "to be decided" for a person to
  fill in. Never commits.

**Definition migrations** are embedded in the binary, one per `schema_version` step, pure
functions on the parsed document (no I/O, no network), deterministic, and **frozen once
released** (fix forward, as for layout migrations). Each has fixtures and tests.

### `version`

`{"name":"spillway-project","version":"0.4.0","lock_format_max":1,"contract":1}` on one line,
frozen like `spillway-env version`. Needs no project and no network.

### `fetch`

`fetch [--rev <commit>]` puts the version pinned by the lock (of the commit) in the cache, with the
rules of "Fetching a version", and changes nothing else. It never hands over. The workstation runs
it before the `check` of a publication, which stays offline.

## Offline behaviour

| Command | Network |
| --- | --- |
| `check` | Never, even if the pinned version is missing (exit 4 instead). |
| `version`, `--help` | Never. |
| `sync`, `fetch` | Only if the pinned version is not cached. |
| `init`, `upgrade` | Only to fetch the checksum file and the binary when not cached; `upgrade --list` to list versions. |

A test proves `check` makes no connection (release URL pointed at a listener that fails the
test if contacted).

## Leaving the submodule

For a project that still has the Spillway submodule: `init` detects a `.gitmodules` entry whose
URL is the Spillway repository and refuses with the steps (`git submodule deinit -f <path>`,
`git rm <path>`, remove the leftover `.git/modules/<path>`), then `init` again. It does not run
them itself: removing a submodule is a project change the operator reviews. Files the project
had copied or linked out of the submodule show up as `path_conflict` and are listed.

## Security

- **Checksums.** Every binary is checked against the release checksum file at `init`/`upgrade`
  and against the lock at every fetch and every execution from the cache. Where a release key is
  configured, the signature of the checksum file is checked too (above). Only the release URL
  compiled into the binary is used.
- **`check` is offline and read-only.** No network, no write, no Git config change.
- **`check` never executes project commands.** Commands declared in the definition are checked
  as data (shape, allowed values); running them happens only in containers, after human
  validation, elsewhere (decision 2026-12-11). Nothing in the lock or the definition is ever
  executed by `spillway-project`; the launcher only executes binaries from `<cache>` whose hash
  matches.
- **`check` needs no secret**: no token, no SSH key, no agent. It runs on a runner (which holds
  no secrets) before the workstation pushes, never reads the GitHub token or any credential, and
  CI can run it without secrets.
- **Model output is untrusted.** The definition may come from a model and the lock may be edited
  in a pull request. Both are parsed as data with limits (file size, nesting depth), no
  templating, no includes. Every path read from them must be relative, inside the project, with
  no `..`; writes never follow a symlink out of the project. A hand-edited lock is caught by
  comparing it with the embedded set.
- **Visible updates.** A version change only happens through `upgrade`, as a diff of the lock,
  the managed files and the definition, reviewed like any change. A pull request that pins
  another version can only make machines fetch an official release that matches its published
  checksums.
- **Cache integrity.** The cache is not world-writable. The system cache of runners, and every
  binary in it, belongs to root and is writable by root only; otherwise it is refused.

## Accessibility of the CLI output

- Meaning never depends on colour. Every line starts with a word (`ok`, `warning`, `error`)
  and the result is in the text and the exit status. Colour is only an addition, used only when
  stdout is a TTY, `NO_COLOR` is unset, `TERM` is not `dumb`, and `--json` is off.
- No spinners, progress bars or cursor movement when stderr is not a TTY; progress lines are
  plain text on stderr and suppressed by `--quiet`.
- No symbols or emoji standing alone for a meaning; no box-drawing tables. Lists are one item per
  line, sorted, so they read well in a screen reader and diff well in a log.
- Messages say what is wrong, where (path first), and what to do next, in plain English. No
  wrapping at a fixed width.
- `--json` gives every result in a stable structure for tools and the `spillway` client.

## Tests

Unit tests on each logic module (`cargo test`):

- **Lock:** parse and write round trip, deterministic bytes, sorted entries, unknown fields
  ignored, missing fields, `lock_format` newer refused, frozen fields readable from a lock of a
  later format.
- **Hashing:** `CRLF`/`LF` give the same hash, empty file, non-UTF-8 refused, ordering.
- **Paths:** absolute paths, `..`, symlink escape, case-only differences.
- **Cache:** lookup, atomic install, concurrent install, checksum mismatch deletes and refuses,
  manual prune.
- **Launcher:** same version runs in place, other version dispatches, loop guard, missing
  version on `check` vs other commands.
- **Managed set:** diff between two sets (added, changed, removed), drift detection, files not
  listed are never touched.
- **Definition migration:** each step on its fixtures, the chain from the oldest schema,
  idempotence, frozen fixtures that must keep passing.
- **Output:** exit code for every problem code, no ANSI sequence when `NO_COLOR` is set or
  stdout is not a TTY, `--json` envelope shape.

End-to-end tests on each command of the built binary, in a temporary Git repository with a fake
release server (a fake `curl` on `PATH`; no test-only override is compiled in):

- `init`, `sync`, `check`, `upgrade`, `version`: exit status, stdout, stderr and `--json` output
  for the success case and each refusal listed above.
- `check` with network forbidden; `check` with the pinned version missing (exit 4).
- A real `git push` to a local bare repository, with the managed pre-push hook installed and a
  fake runner-queue client that runs the command locally, is blocked by a commit with a modified
  managed file and passes after `sync` and a new commit; when the fake client reports the
  runner unreachable (69) the hook waits and retries, and passes once it answers; an interrupt
  aborts the push with 130; with the interval and the limit shortened for the test (test-only
  environment variables), the hook gives up after the limit with a message naming the runner.
- `--rev`: a bad commit with a fixed but uncommitted working tree is refused; a good commit with
  uncommitted drift passes; several refs in one push are all checked; a deleted ref is skipped.
- A project with its own hook manager configuration calling `spillway-project check` (a plain
  shell script stands in for it: no specific manager in the tests).
- The CI matrix runs on Linux and Windows (CRLF checkout case).

## Implementation tasks

Each task is one pull request with its tests; scope `project`.

1. **Lock, paths, hashing.** Lock model, reader and writer, path safety, hashing helpers (in
   `spillway-common` where `spillway-env` can reuse them). Blocked on Q1 for the file name and
   format only; the model can be written first.
2. **Managed set.** Embedding of the managed files in the build, set diffing, drift detection.
   The first content may be placeholders until Q3 is settled.
3. **Fetch, cache, launcher.** Release download, checksum file, cache install, dispatch, loop
   guard. Cache location: see Q2.
4. **`check` and the output layer.** Problem codes, exit statuses, human and `--json` output,
   colour rules. Uses the schema validation from the definition card.
5. **`init` and `sync`.** Hook script, hook installation (Q6), submodule detection.
6. **`upgrade` and definition migrations.** Migration framework and the first step when the
   definition spec defines `schema_version` 1.
7. **Docs and release.** `docs/en/spillway-project.md` (commands, exit codes, hook recipes for
   projects with or without a hook manager); release workflow publishes a binary per target and
   one checksum file.

## Open questions (for the operator; not decided here)

Confirmed by the operator on 2026-12-21: one binary acting as launcher, managed files embedded
in the release, `check --rev`, no downgrade in `upgrade`, refusal while the submodule is present.
Q4 and Q6 confirmed the same day as written below. Q3 and Q5 need more material before a decision (extraction of the rules of existing projects,
agent catalogue).

- **Q1 (closed 2026-12-21).** The lock is `.spillway/lock.toml`.
- **Q2 (closed 2026-12-22). Cache location and cleanup.** Per user on the workstation; a
  root-owned system cache on runners, looked up first. Cleanup is manual only:
  `spillway-project prune` removes the versions of the user's cache, except the running one and
  the one the current project pins. It never touches the system cache.
- **Q3. Detailed list of managed files** (depends on the extraction of rules from the existing
  projects). To decide per category: which agent instructions file(s) and where (a dedicated
  file under `.spillway/` referenced from the project's own instructions, or a managed section
  in a shared file, which breaks "ownership by listing"); whether any file goes under `.claude/` (none
  does since the agent definitions moved to `.spillway/agents/` on 2026-12-28); where the schema goes (`.spillway/schema/`, ...). Settled on 2026-12-22: the
  brief prompt is not a managed file, it is generated on demand.
- **Q4 (closed 2026-12-21). How the pinned version reaches the machines that run `check`.** On the workstation: `init`, `sync` and `upgrade` fetch it; a
  missing version at pre-push fails with exit 4 and says to run `sync`. On runners: a runner
  serves a project through its runq project configuration, installed with the runner account
  (handover task T4); registering a project there, or a lock change seen in a submitted run,
  makes the root-owned installer fetch and verify the pinned version, so the run itself never
  downloads. In CI: a generic recipe downloads the release asset and checks it against the hash
  in the lock before running `check`.
- **Q5. Overlay mechanism.** (a) One overlay file per provided agent, in a project folder,
  that the managed agent definition tells the agent to read; (b) overlay files with the same
  name in a project folder, merged by the tool that launches the agent; (c) defined by the agent
  catalogue card. In every option the overlay is never a managed file.
- **Q7 (closed 2026-12-21).** `spillway-project` goes on the workstation and on runners, not on
  `dev` environments (see "Decisions").
- **Q8 (closed 2026-12-21).** The push waits for the runner (every 30 s, at most 1 h, then a
  manual retry from the interface or the CLI); the workstation may itself be a runner.
- **Q6 (closed 2026-12-21). Hook on a fresh clone.** Only the workstation pushes, so only
  its clones need the hook: `init` and `sync` install it and set `core.hooksPath`, and the `spillway` client
  runs `sync` when it clones or registers a project. Runs on runners work on a snapshot commit
  pushed to the runner's bare repository (runq), so they need no hook; `dev` clones never push.

## Relation to other cards

- **Project definition** (`specs/spec-project-definition.md`, in progress): name, format,
  fields, `schema_version`, semantic checks. This spec only uses it.
- **Brief commands** (`brief prompt`, `brief import`): another card. They will be
  `spillway-project` subcommands and reuse the output layer of task 4.
- **`spillway-env`**: reads `min_version` from `.spillway/`. Settled for `spillway-env` only: the
  minimum is the pinned `version` of `.spillway/lock.toml`. A worktree that pins a newer version
  than the `spillway-env` of its environment is refused (`project_requires_newer`) by
  `workspace.up`, `agent.start`, `workspace.tests-start` and `workspace.changes`; reading and
  clean-up commands keep working, and an equal or older pin is accepted. The other binaries are
  not covered by this. Possible owner of Q6 (a), and of installing the binary on runners
  (Q4).
- **Runners / runq**: the pre-push run that calls `check --rev`, how the hook submits it, and Q8.
- **CI**: Spillway's own CI and the generic recipe for projects (Q4).
- **Publication**: release assets per target, checksum file, signature.
- **Agent catalogue**: content of the managed agent definitions and the overlay (Q5).

## Done when

- `cargo test` and the end-to-end suite pass on Linux and Windows.
- On a sample project: `init --version` then commit and push; a commit with a hand edit of a
  managed file is refused at push with exit 1 and a line naming the file and `sync`; `sync` fixes it; `check` passes
  with the network off; `upgrade --to` produces a reviewable diff of the lock, the managed files
  and the definition.

## Out of scope

- The definition's fields and the brief commands (other cards).
- Lints, formatters, business CI: they belong to each project.
- Automatic upgrades: an upgrade is always started by the operator.
