# Spec: the project definition and its JSON Schema

Date: 2026-12-21. Area: `spillway-project` (Rust workspace), scope `specs` for this document.
Draft schema: [`project-definition.schema.json`](project-definition.schema.json) (JSON Schema
2020-12). Related: [`spec-spillway-project.md`](spec-spillway-project.md) (the
`spillway-project` binary and its lock file, written in parallel; this spec does not redefine
the lock file), the `spillway-env` contract (how workspace commands are run).

## Why

Spillway carries the method (agents, orchestration, base conventions); each project carries its
technology. The project declares that technology in one **definition file**, validated by a
JSON Schema (decision of 2026-12-11). The definition is written by a human or by a model during
the guided project creation, and reviewed like code. It is separate from the lock file: the
definition is written by people or models, the lock file only by the machine.

The schema is the **single source** of the brief prompt: Spillway generates the prompt given to
the model from the schema's `description`, `enum` and `examples`. The prompt is never maintained
by hand, so the descriptions in the schema are written for a model that knows nothing about
Spillway.

## Principles

- **Spillway never chooses the project's technology.** Languages and test tools are free
  strings with examples, never an enum that excludes others. No lint or CI is imposed.
- **Facts, not guesses.** The model describes facts. When a fact is unknown it writes the
  explicit value `"to-be-decided"` (where the schema allows it) and adds an entry to
  `open_questions`. The human completes them before final validation.
- **Agents are deduced, not chosen by the model.** `agents` and `conventions` are overrides;
  the agent catalog (separate spec) deduces the rest from the facts with deterministic rules.
- **Declared commands run in a container, except workspace commands**, and their first run is
  validated by a human. `workspace.up` and `workspace.down` start and stop the workspace's
  containers, so they run outside any container, on the environment under the agent account
  (operator decision, 2026-12-21). Validating a definition never runs anything it declares.
- **No secret** in the definition, nor in the starting prompt.
- **No `null`.** An optional field is omitted, never set to `null` (TOML has no null; see
  storage format).

## File name and storage format

The definition is **`.spillway/project.toml`** (operator decision, 2026-12-21): comments
allowed, readable in review, and the same format as the lock file `.spillway/lock.toml`. JSON
was the alternative (no conversion, the model's native output) and is not accepted.

The **JSON Schema** still validates it: the file is parsed into a JSON value (tables become
objects, arrays stay arrays, integers, booleans and strings unchanged; TOML dates are refused,
they have no meaning in the schema) and that value is validated. The schema avoids every
construct that TOML cannot express (`null`, mixed-type arrays). Every error carries the TOML
line number, mapped from the JSON pointer through the parser's spans.

The brief step accepts the model's JSON output and `spillway-project` writes it out as TOML.
A `.spillway/project.json` next to it is an error (`definition_ambiguous`, with a hint to
delete it), and a missing definition is `definition_missing`.

The schema file itself is a managed file (copied into the project, fingerprint in the lock
file, see `spec-spillway-project.md`), so an editor can validate the definition offline.

## Fields

Path notation below is the JSON pointer used in error messages. "TBD" means the field accepts
`"to-be-decided"`.

### Mandatory

| Field | Type | Notes |
| --- | --- | --- |
| `/schema_version` | integer | Schema version the file follows (1 for this draft). Written by Spillway. |
| `/project/name` | name | The repository name: last segment of the forge path. |
| `/languages` | list of strings (1 to 20), or TBD | Free names, most important first: `["TypeScript"]`, `["Rust", "Python"]`. |

A "name" is 1 to 100 characters of `A-Z a-z 0-9 . _ -`, not starting with `.` or `-`.

### Optional

| Field | Type | Notes |
| --- | --- | --- |
| `/project/group` | name | One level above projects. The project id is `[<group>/]<name>`. |
| `/project/remote` | `<forge>/<owner>/<repo>` | E.g. `github/acme/demo-site`. Its last segment must equal `/project/name` (semantic check). |
| `/project/description` | string ≤ 1000 | For people and agents. |
| `/project/surfaces` | list of `ui`, `service`, `library`, `cli`, or TBD | Parts of the project; the agent catalogue activates agents from it. Absent or TBD: both sides (`spec-agent-catalogue.md`). |
| `/workspace/up` | argv, or TBD | Starts one workspace. **Absent: the workspace is a worktree only** (no URL). |
| `/workspace/down` | argv, or TBD | Stops and removes what `up` created. |
| `/workspace/timeout_seconds` | integer 1–1800 | Omitted: the environment's default (300 s). Capped by the environment's maximum (1800 s), both settable per environment (decision 2026-12-21). |
| `/workspace/reads` | list of relative paths | At most 100. Files and folders that `up` and `down` read without their argv naming them; the operator's approval covers their content (see "Workspace commands"). |
| `/workspace/env_file` | `{ "path": relative path, "variables": map }` | At most 50 variables. Environment file filled in for each workspace (see "Environment file"). |
| `/workspace/limits/cpus` | number 0.01–1024 | CPUs of each workspace container. Omitted: the environment's value (see "Container limits"). |
| `/workspace/limits/memory` | `<n>m` (8–999999) or `<n>g` (1–999) | Memory of each workspace container, in MiB or GiB. Omitted: the environment's value. |
| `/workspace/limits/pids` | integer 1–4194304 | Processes and threads of each workspace container. Omitted: the environment's value. |
| `/workspace/containers/<name>` | object, at most 8 | The containers of a workspace when agents are isolated (see "Declared containers"). |
| `/tests/unit` | test tool | `{ "tool": <free name or TBD>, "command": <argv or TBD> }` |
| `/tests/e2e` | test tool | Same shape; run against a started workspace. |
| `/container/requires` | list of capability names | Engine capabilities the project needs (`network-aliases`, `memory-limit`…, list in `specs/spec-container-engine.md` section 5). The engine is chosen per environment, never by the project; compatibility is judged on capabilities, never on the engine kind (decisions of 2026-12-21). Absent: any engine. |
| `/agents/isolation` | `standard`, `sandbox` or `container` | Default `standard`: agents run under the shared agent account. `sandbox`: the environment's own programs, confined to the workspace's worktree (`spec-sandbox-mode.md`; the images are ignored, warning `agent_image_unused`). `container`: one container per agent, only its workspace's worktree mounted (`spec-spillway-env`, section 6; decision of 2026-12-22). |
| `/agents/image` | image reference pinned by digest, or TBD | Image of the agents in containers, registry included; a tag alone is refused (decision of 2026-12-26). Final validation: `agent_image_missing` when `isolation` is `container` and no image is declared at all. |
| `/agents/roles/<role>` | `{ "image": image reference pinned by digest, or TBD }` | Image of one role, instead of `/agents/image`. A role still to be decided does not fall back to the default. |
| `/agents/<key>` | `{ "enabled": bool, "overlay"?: path }` | Keys defined by `spec-agent-catalogue.md`. `isolation`, `image` and `roles` are not agent names. |
| `/conventions/<key>` | same | Keys defined by the agent catalog spec. |
| `/runs/...` | object | Optional; how runners prepare the project's runs (see below). |
| `/github/default_branch` | branch name | Expected default branch on GitHub. Omitted: whatever GitHub has. See "Expected GitHub settings". |
| `/github/reviews` | `{ "code"?: name, "security"?: name }` | Checks of the two reviews Spillway requires, as GitHub shows them. |
| `/github/rules` | list of rulesets | At most 50. Rulesets expected on GitHub, all active. |
| `/open_questions` | list of `{ "field"?: pointer, "question": string }` | At most 50. Must be empty before final validation. |

**Argv.** A command is a list of strings: the program, then one item per argument. The program
is either a name looked up in `PATH` or a path relative to the repository root (e.g.
`.spillway/workspace-up.py`). No shell runs it: pipes, `&&`, globs and `$VAR` have no meaning;
a project that needs them writes a script in any language and declares that script. 1 to 64
items, the program ≤ 300 characters without whitespace or NUL, each argument ≤ 4096 characters
without NUL.

**Workspace commands.** `spillway-env` runs `up` and `down` as specified in its contract:
without a shell, from the worktree, with `SPILLWAY_WORKSPACE_SLUG`, `SPILLWAY_WORKSPACE_NAME`,
`SPILLWAY_WORKSPACE_HOST`, `SPILLWAY_WORKSPACE_URL`, `SPILLWAY_ENV_NAME`,
`SPILLWAY_EDGE_NETWORK`, `SPILLWAY_RUNNER`, `SPILLWAY_CONTAINER_CPUS`, `SPILLWAY_CONTAINER_MEMORY`,
`SPILLWAY_CONTAINER_PIDS`, `SPILLWAY_CONTAINER_CAPABILITIES`, `SPILLWAY_GROUP_CONTEXT` (when the
project's group has a cloned [shared context](spec-groups.md)), and a time limit (`timeout_seconds` capped by the environment). The
definition only declares them; this spec does not change how they run.

**What their approval covers** (operator decision, 2026-12-26). The operator approves each command
with the content of the files it runs: a modified script asks for a new approval. `spillway-env`
finds the files the argv names. It cannot know what a tool reads by itself, which would tie Spillway
to that tool: the project lists it in `workspace.reads` (compose file, makefile, container build
file, scripts called by a script). The field is optional and was added without a schema version
change, as `runs.image`: a Spillway release that predates it refuses it as an unknown field.

**Environment file.** The optional table `[workspace.env_file]` names a file that Git ignores and the
variables `spillway-env` writes there at each start, so that two workspaces of a project share neither
a name nor a port. The project chooses the file and the names: Spillway knows none of its tools. A
value may hold `{slug}`, `{name}`, `{host}`, `{url}` and `{port:<label>}`, and no other brace, no quote
and no backslash. A container of the workspace may publish a `{port:<label>}` on `127.0.0.1`, and no other
port (`spec-container-engine.md`, criterion 5). The variables are written to the file only: given to `up` and `down` as environment
variables, they could change what an approved command does. Since its content differs in each
workspace, the file may not be one that their approval covers (`env_file_covered`). The table was
added without a schema version change, as `runs.image`.

**Container limits** (operator decision, 2026-12-22). The optional table `[workspace.limits]`
replaces, field by field, the values the environment suggests for each workspace container
(`SPILLWAY_WORKSPACE_CONTAINER_CPUS`, `_MEMORY`, `_PIDS`; defaults 1, `512m`, 256). A declared value may be
lower or higher than the environment's. The result is the *applicable limit*: `spillway-env` hands
it to the workspace commands in `SPILLWAY_CONTAINER_*`, and warns about a container whose own limit
is above it (`spec-container-engine.md`, section 7.1). The exception covers workspace containers
only: the environment's quotas (workspaces, runs) stay per environment, and there is no quota per
project.

**Declared containers** (spec of 2026-12-26, for isolated projects only). When
`agents.isolation` is `sandbox` or `container`, an agent wrote what the workspace runs, so `up` and `down` are
not run on the environment. The project declares its containers instead, and `spillway-env` creates
them itself: what the schema does not express (a mount of the environment, a device, a privilege,
the environment's network, a restart policy) cannot be asked for. Each entry of
`[workspace.containers]` has an `image` pinned by digest, and optionally `command`, `env`, `port`,
`worktree` (`read-only` or `read-write`, mounted in `/workspace`), `volumes`, `tmpfs`, `user` and
`capabilities` (the engine's allowlist). One of them declares `port` and serves the URL. The
containers of a workspace reach each other by name and have no way out to the internet.
`workspace.limits` applies to each, but never above the environment's own values. A project that is
not isolated keeps its free commands; it may declare containers too, which are not used. The table
was added without a schema version change, as `runs.image`.

**Agents and conventions.** Reserved as maps of enable flags, with an optional `overlay` (a file
of project-specific instructions added to the agent or convention). Keys are lowercase
kebab-case; the agent catalog spec defines the valid keys and what an absent key means. Until
then the schema accepts any well-formed key, and `check` reports keys unknown to the installed
catalog (`unknown_agent`, `unknown_convention`).

**Overlay and template paths** are relative to the repository root, with `/` separators, no
absolute path and no `..` segment (enforced by the schema pattern).

### Field dependencies (`if`/`then` in the schema)

An enabled convention makes its tool mandatory. The draft carries two rules, with provisional
keys until the catalog spec names them:

- `conventions.unit-tests.enabled = true` → `tests.unit` is required.
- `conventions.e2e-tests.enabled = true` → `tests.e2e` and one of `workspace.up` and `workspace.containers` are required.

Every future dependency between fields goes in the schema's top-level `allOf` the same way,
with a `description` that says the rule in one sentence (it ends up in the brief prompt).

### Expected GitHub settings (`github`)

Status: decided on 2026-12-26.

Optional. The rulesets and the default branch the project expects on GitHub. Spillway compares them
with what GitHub has, shows each difference on the project page, and builds from them the JSON file
that a person imports on GitHub (*New ruleset*, then *Import a ruleset*). **Spillway never changes a
ruleset**: it has no permission to. It proposes no branch of its own either.

One `[[github.rules]]` table per ruleset:

| Field | Notes |
| --- | --- |
| `name` | Mandatory, unique. Spillway finds the ruleset on GitHub by this exact name. |
| `branches` or `tags` | Exactly one of them. Names or patterns, without `refs/`; `~DEFAULT_BRANCH` and `~ALL` as on GitHub. |
| `except` | Names or patterns left out. |
| `pull_request` | Table: `approvals` (0 to 10), `dismiss_stale_approvals`, `code_owners`, `last_push_approval`, `resolved_threads`, `merge_methods`. `{}` asks for a pull request without a review. Branches only. |
| `reviews` | `true`: the review of the pull request and the separate review of its security must pass. Branches only; at least one ruleset sets it. |
| `block_creation`, `block_update`, `block_deletion`, `block_force_push` | `true` to forbid it. |
| `linear_history`, `signed_commits` | `true` to require it. |

- **Omitted means off**, and is compared as such: a ruleset that is stricter on GitHub than in the
  definition is a difference too.
- A ruleset that requires nothing is refused, so that an entry never looks like a protection.
- Codes: `github_reviews_missing`, `github_reviews_same`, `github_rule_target`,
  `github_rule_empty`, `github_rule_duplicate`, `github_rule_pattern`
  (`refs/` in a name), `github_rule_field_unused`,
  `github_rule_conflict` (a linear history with merge commits only). They apply to drafts too.
- **Read on the default branch only, from GitHub**, never in a workspace: an agent cannot change
  what is expected from its own branch, only through a pull request that a person reviews.
- **Who may bypass a ruleset is not declared.** GitHub shows that list only to those who can edit the
  ruleset, which Spillway cannot: it could never be verified. The interface says so.
- **Spillway requires two checks, and only two**: the review of the pull request and the separate
  review of its security. A definition with rulesets and none that sets `reviews` is refused
  (`github_reviews_missing`).
- **The project names its two checks** in `[github.reviews]`, `code` and `security`, exactly as
  GitHub shows them. Omitted: `spillway/review-code` and `spillway/review-security`. The same name
  twice is refused (`github_reviews_same`): the security review is a separate one.
- **Every other check is the project's own** (build, tests, lint...): it is not declared here, it is
  not in the file to import, and one that GitHub requires besides is shown without being compared.
  Neither is the requirement of an up-to-date branch, which goes with these checks.
- **The app behind the two checks is not declared.** Whoever can report a check on the repository can
  report one of that name. A project that wants to pin the app does it on GitHub; Spillway does not
  report it as a difference.
- **The project's own CI runs the two reviews and reports them** under these names (decided on
  2026-12-26). Spillway publishes nothing on GitHub and asks for no permission to. Without a report,
  GitHub blocks every merge the ruleset covers.
- Rule types of GitHub that this table does not name (merge queue, code scanning, deployments...)
  are not declared. One found in a ruleset of the same name is a difference: never "compliant".
- Added without a schema version change, as `workspace.limits`: a Spillway that predates the field
  refuses it as unknown.

### `runs`

Optional. It describes how a runner prepares and runs this project's offloaded runs. It stays in
the definition (operator decision, 2026-12-21): runner preparation is project technology, so it
is versioned with the project, validated by the schema and visible in review, not kept in a
runner-side configuration. The runq spec reads it; it may add fields through a schema migration.

| Field | Notes |
| --- | --- |
| `/runs/project_name` | Name of the project on the runner side, when it differs. The run queue takes `[a-z0-9][a-z0-9_-]{0,63}`. |
| `/runs/prepare` | Argv run in the working directory before each run (`["npm", "ci"]`). |
| `/runs/env` | Non-secret variables for every run; names `^[A-Z_][A-Z0-9_]*$`, `SPILLWAY_` prefix reserved, at most 50. A runner also refuses the names Bash keeps for itself (`BASH*`, `IFS`, `UID`...) and `RUNQ_*`. |
| `/runs/env_template` | Relative path of a `.env` template for tests: names and placeholder values only. |
| `/runs/image` | Image of the run that executes the end-to-end tests, pinned by digest (`registry/path[:tag]@sha256:digest`; a tag alone is refused), or `"to-be-decided"` in a draft. Optional; a runner refuses an e2e run without it (`spec-runner-e2e.md`). Also the image of every test on a workstation without a runner, where `agents.image` is taken without it (`spec-container-engine.md`, section 7.4). |

`runs.image` was added without a schema version change: every existing definition stays valid. A
Spillway release that predates the field refuses a definition that has it, as an unknown field.
This choice and the field were taken by the project coordinator on 2026-12-24: reversible, not yet
confirmed by the operator.

### Examples

Minimal (a project whose workspaces are worktrees only):

```toml
schema_version = 1
languages = ["C"]

[project]
name = "demo-lib"
```

Full:

```toml
# Comments are allowed: say why, not what.
schema_version = 1
languages = ["TypeScript", "Python"]

[project]
name = "demo-site"
group = "shop"
remote = "github/acme/demo-site"
description = "Marketing site of a small bakery, with an order form."

[workspace]
up = ["podman", "compose", "up", "--detach", "--build"]
down = ["podman", "compose", "down", "--volumes"]
reads = ["compose.yaml", ".spillway/scripts"]
timeout_seconds = 300

[workspace.limits]
cpus = 2
memory = "1g"

[tests]
unit = { tool = "vitest", command = ["npx", "vitest", "run"] }
e2e = { tool = "to-be-decided", command = "to-be-decided" }

[runs]
# The image of the end-to-end test run; replace the digest with the real one.
image = "docker.io/library/node:22@sha256:0000000000000000000000000000000000000000000000000000000000000000"

[container]
requires = ["network-aliases"]

[agents]
review-code = { enabled = true, overlay = ".spillway/overlays/review-code.md" }
dev-back = { enabled = false }

[conventions]
unit-tests = { enabled = true }
e2e-tests = { enabled = true }

[github]
default_branch = "develop"

# The two checks of the project's CI that report the reviews.
[github.reviews]
code = "Code review"
security = "Security review"

# One table per ruleset expected on GitHub.
[[github.rules]]
name = "Pull request before merge"
branches = ["main", "develop"]
pull_request = { approvals = 1 }
reviews = true
block_deletion = true
block_force_push = true

[[github.rules]]
name = "Version tags"
tags = ["v*"]
block_deletion = true
block_force_push = true

[[open_questions]]
field = "/tests/e2e/tool"
question = "Which end-to-end test tool should the project use?"
```

The full example is schema-valid (a draft) but **not final**: it holds `"to-be-decided"` values
and an open question.

## Validation

Three levels, each a superset of the previous one. None of them runs a declared command.

1. **Draft** (brief loop, `spillway-project brief import`, see
   `spec-project-brief.md`): size limits, parse, JSON Schema.
   `"to-be-decided"` and open questions are accepted.
2. **Final** (`spillway-project check`, also in the pre-push run): draft, plus no
   `"to-be-decided"` anywhere (`definition_undecided`, one error per occurrence) and an empty
   `open_questions` (`open_questions_pending`). The CLI walks the human through them first.
3. **Semantic** (`spillway-project check`, same run): checks the schema cannot express.
   - `remote` last segment equals `project.name` (`project_name_mismatch`).
   - The program of each command exists: a relative path must be a file tracked in the
     repository (`command_not_found`); a bare name cannot be resolved outside the container
     it runs in, so `check` only verifies it when the target image is known, otherwise it
     reports `command_unverified` as a **warning**. `check` looks the program up; it never
     executes it.
   - `container.requires` only names known capabilities (enforced by the schema). Matching
     them against an environment's engine is not `check`'s job: `spillway-env` refuses
     `workspace.up` with `capability_missing`, and the overflow choice skips environments
     that lack one (`specs/spec-container-engine.md`).
   - Overlay and template files exist (`file_not_found`).
   - `tests.e2e` without `runs.image` is a **warning** (`e2e_image_missing`): a runner refuses
     those tests.
   - `workspace.env_file.path` is not a file that the approval of `up` or `down` covers
     (`env_file_covered`).
   - One of `workspace.containers` declares `port`, and only one (`workspace_port`). Containers
     declared by a project whose agents are not isolated (`workspace_containers_unused`), and an
     `up` command without containers when they are (`workspace_up_unused`), are **warnings**.
   - Agent and convention keys exist in the installed catalog (`unknown_agent`,
     `unknown_convention`).
   - Secret-looking values (below), as warnings.

### Security

The definition is **untrusted input**: it may come straight from a model.

- **Size limits before parsing**: file ≤ 64 KiB (`definition_too_large`), nesting depth ≤ 32
  (`definition_too_deep`). The schema bounds every string (`maxLength`), list (`maxItems`) and
  map (`maxProperties`), so validation cost stays bounded.
- **Strict schema**: `additionalProperties: false` everywhere except the keyed maps, whose keys
  are constrained by `propertyNames`. Unknown fields are errors, not ignored.
- **Never executed by validation.** No level runs, sources or evaluates anything from the
  definition. Declared commands run later (in a container, except workspace commands), and the
  first run of each command (and of each changed command) waits for a human's approval, given for the
  exact commands the human reviewed (by their fingerprint); that approval flow
  belongs to the runner and `spillway-env` specs.
- **No shell**: argv lists only, so no quoting or injection surface in Spillway itself.
- **Paths** cannot escape the repository (no absolute path, no `..`).
- **Secrets.** `check` warns (`secret_suspected`, warning, exit status unchanged) when:
  a key under `runs.env` contains `SECRET`, `TOKEN`, `PASSWORD`, `PASSWD`, `API_KEY`,
  `PRIVATE_KEY` or `CREDENTIAL`; or any string value matches a well-known credential shape
  (forge token prefixes, cloud access-key prefixes, `-----BEGIN ... PRIVATE KEY-----`); or a
  string of 32+ characters has high entropy and no spaces. The warning gives the JSON pointer
  and **never prints the value** (it shows its first 4 characters and its length). The digest of
  an image reference (`runs.image`, `agents.image`, the role images) is not searched. The same
  checks run on the `env_template` file. The heuristics are a safety net, not a guarantee.
- **Correction loop.** Error messages sent back to the model quote the pointer, the rule and the
  expected shape, never the rejected value beyond 80 characters.

## Error messages

One problem per line, plain text, on stderr; results on stdout. Format:

```
<file>:<line>:<json-pointer>: error[<code>]: <message>
  hint: <how to fix it>
```

Example:

```
.spillway/project.toml:12:/workspace/up/0: error[schema_violation]: must not be empty (rule: minLength 1)
  hint: the first item is the program to run, e.g. ["podman", "compose", "up"]
.spillway/project.toml:18:/tests: error[schema_violation]: missing required field "unit", because conventions/unit-tests is enabled
  hint: declare the unit test tool, or disable the convention
.spillway/project.toml:21:/tests/unit/command/2: warning[secret_suspected]: looks like a secret (value "ghp_…", 40 characters)
  hint: remove it; secrets are supplied by the runner, never committed
```

- The pointer is `""` (written `/`) for the whole document. The line is that of the TOML key
  (or of its table header when the key is missing); `0` when no line applies.
- **Accessibility**: the words `error` and `warning` are always written; colour is an optional
  addition when stdout is a terminal and `NO_COLOR` is unset, never the only signal. No box
  drawing, no emoji, no alignment that relies on a fixed-width font; each line reads on its own
  with a screen reader. Messages are English.
- `--json` prints one object per problem: `{"severity","code","pointer","message","hint"}` plus
  `line` when known, for the interface and the brief loop.
- The brief loop wraps the same problems in a correction message to paste back to the model
  verbatim ("Your JSON is not valid. Fix only these fields: ..."), generated, never hand-written.
- Exit status: `0` valid (warnings allowed), `1` invalid, `2` usage error or unreadable file.

Codes: `definition_missing`, `definition_ambiguous`, `definition_too_large`,
`definition_too_deep`, `definition_parse_error`, `schema_version_missing`,
`definition_outdated` (older `schema_version`: run `spillway-project upgrade`),
`definition_too_new` (newer `schema_version`: update `spillway-project`), `schema_violation`
(with the failing keyword in the message), `definition_undecided`, `open_questions_pending`,
`project_name_mismatch`, `command_not_found`, `file_not_found`,
`unknown_agent`, `unknown_convention`,
`agent_image_missing`, `workspace_port`, `github_reviews_*`, `github_rule_*`; warnings
`command_unverified`, `agent_image_unused`, `secret_suspected`, `workspace_containers_unused`,
`workspace_up_unused`.
Codes are stable; messages may change.

## Migration rules

- `schema_version` is an integer tied to the Spillway version: each Spillway release reads and
  writes **exactly one** schema version, listed in its release notes. Because the schema is
  strict (`additionalProperties: false`), **any** change to the schema, even adding an optional
  field, bumps `schema_version`. Exception: until the first Spillway release, version 1 is a draft
  and optional fields are added to it in place (`workspace.limits`, 2026-12-22), so that existing
  definitions stay valid without a migration.
- `check` with an older version fails with `definition_outdated`; with a newer one, with
  `definition_too_new`. It never migrates on its own.
- `spillway-project upgrade` migrates the definition (together with the managed files, see
  `spec-spillway-project.md`): it applies migrations `N → N+1` in sequence, each a pure function
  on the JSON tree, then validates the result at the **draft** level. It prints the diff and
  asks for confirmation (`--yes` to skip, `--dry-run` to only print). It is idempotent: a
  definition already at the current version is left untouched.
- A migration never invents a fact: a new mandatory field that cannot be derived is written as
  `"to-be-decided"` with an entry in `open_questions`, so the next `check` asks the human.
- A migration that removes or renames a field keeps the old value under its new name, or, when
  it has no equivalent, moves it to an `open_questions` entry so nothing is silently lost.
- Migrations are frozen once released, and each has a fixture pair (before, after) in the tests.

## Tests

Unit tests (in `spillway-project`, no network, no container):

- The schema file is valid JSON and valid against the 2020-12 meta-schema; every `examples`
  value in the schema validates against its own subschema.
- Minimal and full examples of this spec: valid as drafts; the full one fails final validation
  with exactly `definition_undecided` × 2 and `open_questions_pending`.
- One failing fixture per rule: each mandatory field missing, unknown field at each level, bad
  name, bad `remote`, empty argv, whitespace in the program, NUL in an argument, absolute and
  `..` paths, `SPILLWAY_` variable, null value, each `if`/`then` dependency, each size limit
  (one byte over 64 KiB, depth 33, `maxItems` + 1).
- The TOML form and its JSON tree give the same result and the same pointers; each error
  carries the right line; a TOML date is refused; a stray `project.json` gives
  `definition_ambiguous`.
- Error output: pointer, code and hint for each case; `--json` shape; no ANSI escape when
  `NO_COLOR` is set or stdout is not a terminal; the rejected value is never printed in full.
- Secret heuristics: each pattern warns, ordinary values (`NODE_ENV=test`, a URL without
  credentials) do not; the value is masked in the message.
- Migrations: each fixture pair; idempotence; never-invent rule.

End-to-end tests on `spillway-project check` (temporary Git repository):

- Exit status `0` on the minimal example, `1` on an invalid one, `2` on an unreadable file;
  `definition_missing` and `definition_ambiguous`.
- **Nothing is executed**: a definition whose commands would create a marker file
  (`["touch", "marker"]`, and a repository script that does the same) passes `check` and the
  marker never appears.
- `command_not_found` for a relative program not tracked in the repository.
- `definition_outdated` on a definition with an older `schema_version`, then
  `spillway-project upgrade --yes` followed by `check` passes (once migrations exist; with only
  version 1, a fixture schema version 0 is used in the test build).
- `check --rev` runs in the pre-push run on a runner and blocks a push with an invalid definition.

## Open questions

- **File name and format** (closed 2026-12-21): `.spillway/project.toml`.
- **Agent catalog** (closed 2026-12-23): see `spec-agent-catalogue.md`.
- **Container engine** (closed 2026-12-21): engine per environment, compatibility by required
  capabilities (`container.requires`). Still to confirm: the initial capability names.
- **Workspace commands vs. "only in a container"** (closed 2026-12-21): workspace commands run
  outside any container; their human approval covers them, and since 2026-12-26 the scripts they
  run. Confirmed on 2026-12-26: only an isolated project declares its containers instead
  (`spec-hostile-agent.md`).
- **`workspace.down` when `up` is declared** (closed 2026-12-21): stays optional; `spillway-env`
  removes leftover `ws-<slug>-*` containers, volumes and networks.
- **Default and maximum `timeout_seconds`** (closed 2026-12-21): 300 s and 1800 s, settable per
  environment.
- **Container limits per project** (closed 2026-12-22): optional `[workspace.limits]`.
- **`runs` section** (closed 2026-12-21): kept in the definition.
- **Minimum Spillway version**: lives in the lock file (`spec-spillway-project.md`), not here;
  to confirm when that spec lands.

## Out of scope

- The lock file, managed files and the `spillway-project` commands other than what `check` and
  `upgrade` do with the definition (`spec-spillway-project.md`).
- The agent catalog and its activation rules.
- The brief prompt's wording beyond "generated from the schema", and the guided creation UI.
- How commands are run (container, approval flow): `spillway-env` and runner specs.
