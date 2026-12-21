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
- **Declared commands only ever run in a container**, and their first run is validated by a
  human. Validating a definition never runs anything it declares.
- **No secret** in the definition, nor in the starting prompt.
- **No `null`.** An optional field is omitted, never set to `null` (TOML has no null; see
  storage format).

## File name and storage format

The definition lives in the project's `.spillway/` folder. Two options, **not decided** (open
question « Fichier de définition de projet »):

| Option | File | For | Against |
| --- | --- | --- | --- |
| A | `.spillway/project.json` | What the model outputs (structured output); no conversion; the schema applies as is | No comments; less pleasant to edit by hand |
| B | `.spillway/project.toml` | Consistent with the other TOML configuration files of Spillway; comments allowed | Converted to a JSON tree before validation; TOML has no null; `upgrade` cannot keep comments easily |

Either way the **same JSON Schema** validates the definition: the file is parsed into a JSON
value (for TOML: tables become objects, arrays stay arrays, integers and strings unchanged;
dates are refused, they have no meaning in the schema) and that value is validated. The schema
avoids every construct that TOML cannot express (`null`, mixed-type arrays at top level).

If option B is chosen, the brief step still accepts the model's JSON and `spillway-project`
writes it out as TOML. In both options, finding **both** files is an error
(`definition_ambiguous`), and finding none is an error (`definition_missing`).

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
| `/workspace/up` | argv, or TBD | Starts one workspace. **Absent: the workspace is a worktree only** (no URL). |
| `/workspace/down` | argv, or TBD | Stops and removes what `up` created. |
| `/workspace/timeout_seconds` | integer 1–3600 | Capped by the environment's own maximum. |
| `/tests/unit` | test tool | `{ "tool": <free name or TBD>, "command": <argv or TBD> }` |
| `/tests/e2e` | test tool | Same shape; run against a started workspace. |
| `/container/engine` | `any`, `podman`, or TBD | Compatibility requirement, not a choice: the engine is chosen per environment (2026-12-21); default `any`. Only engines with a Spillway adapter are listed (Podman today); a new adapter adds its value in a new schema version. |
| `/agents/<key>` | `{ "enabled": bool, "overlay"?: path }` | Keys defined by the agent catalog spec. |
| `/conventions/<key>` | same | Keys defined by the agent catalog spec. |
| `/runs/...` | object | **Proposed** (see below). |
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
`SPILLWAY_EDGE_NETWORK`, and a time limit (`timeout_seconds` capped by the environment). The
definition only declares them; this spec does not change how they run.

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
- `conventions.e2e-tests.enabled = true` → `tests.e2e` and `workspace.up` are required.

Every future dependency between fields goes in the schema's top-level `allOf` the same way,
with a `description` that says the rule in one sentence (it ends up in the brief prompt).

### `runs` (proposed, not imposed)

Proposed by the runq card, kept optional and marked "PROPOSED" in the schema; the runq spec may
move, rename or drop it.

| Field | Notes |
| --- | --- |
| `/runs/project_name` | Name of the project on the runner side, when it differs. |
| `/runs/prepare` | Argv run once in the run's container before the runs (`["npm", "ci"]`). |
| `/runs/env` | Non-secret variables for every run; names `^[A-Z_][A-Z0-9_]*$`, `SPILLWAY_` prefix reserved, at most 50. |
| `/runs/env_template` | Relative path of a `.env` template for tests: names and placeholder values only. |

### Examples

Minimal (a project whose workspaces are worktrees only):

```json
{
  "schema_version": 1,
  "project": { "name": "demo-lib" },
  "languages": ["C"]
}
```

Full:

```json
{
  "schema_version": 1,
  "project": {
    "name": "demo-site",
    "group": "shop",
    "remote": "github/acme/demo-site",
    "description": "Marketing site of a small bakery, with an order form."
  },
  "languages": ["TypeScript", "Python"],
  "workspace": {
    "up": ["podman", "compose", "up", "--detach", "--build"],
    "down": ["podman", "compose", "down", "--volumes"],
    "timeout_seconds": 300
  },
  "tests": {
    "unit": { "tool": "vitest", "command": ["npx", "vitest", "run"] },
    "e2e": { "tool": "to-be-decided", "command": "to-be-decided" }
  },
  "container": { "engine": "podman" },
  "agents": {
    "code-review": { "enabled": true, "overlay": ".spillway/overlays/code-review.md" },
    "back-dev": { "enabled": false }
  },
  "conventions": {
    "unit-tests": { "enabled": true },
    "e2e-tests": { "enabled": true }
  },
  "runs": {
    "prepare": ["npm", "ci"],
    "env": { "NODE_ENV": "test", "TZ": "UTC" },
    "env_template": ".env.test.example"
  },
  "open_questions": [
    { "field": "/tests/e2e/tool", "question": "Which end-to-end test tool should the project use?" }
  ]
}
```

The full example is schema-valid (a draft) but **not final**: it holds `"to-be-decided"` values
and an open question.

## Validation

Three levels, each a superset of the previous one. None of them runs a declared command.

1. **Draft** (brief loop, `spillway-project brief validate` or equivalent, see
   `spec-spillway-project.md` for the command names): size limits, parse, JSON Schema.
   `"to-be-decided"` and open questions are accepted.
2. **Final** (`spillway-project check`, also in the pre-commit hook): draft, plus no
   `"to-be-decided"` anywhere (`definition_undecided`, one error per occurrence) and an empty
   `open_questions` (`open_questions_pending`). The CLI walks the human through them first.
3. **Semantic** (`spillway-project check`, same run): checks the schema cannot express.
   - `remote` last segment equals `project.name` (`project_name_mismatch`).
   - The program of each command exists: a relative path must be a file tracked in the
     repository (`command_not_found`); a bare name cannot be resolved outside the container
     it runs in, so `check` only verifies it when the target image is known, otherwise it
     reports `command_unverified` as a **warning**. `check` looks the program up; it never
     executes it.
   - `container.engine` is compatible with the current environment's engine
     (`engine_incompatible`), and with the engines of the environments the project may
     overflow to (rule owned by the open question on the engine requirement).
   - Overlay and template files exist (`file_not_found`).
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
  definition. Declared commands run later, in a container only, and the first run of each
  command (and of each changed command) waits for a human's approval; that approval flow
  belongs to the runner and `spillway-env` specs.
- **No shell**: argv lists only, so no quoting or injection surface in Spillway itself.
- **Paths** cannot escape the repository (no absolute path, no `..`).
- **Secrets.** `check` warns (`secret_suspected`, warning, exit status unchanged) when:
  a key under `runs.env` contains `SECRET`, `TOKEN`, `PASSWORD`, `PASSWD`, `API_KEY`,
  `PRIVATE_KEY` or `CREDENTIAL`; or any string value matches a well-known credential shape
  (forge token prefixes, cloud access-key prefixes, `-----BEGIN ... PRIVATE KEY-----`); or a
  string of 32+ characters has high entropy and no spaces. The warning gives the JSON pointer
  and **never prints the value** (it shows its first 4 characters and its length). The same
  checks run on the `env_template` file. The heuristics are a safety net, not a guarantee.
- **Correction loop.** Error messages sent back to the model quote the pointer, the rule and the
  expected shape, never the rejected value beyond 80 characters.

## Error messages

One problem per line, plain text, on stderr; results on stdout. Format:

```
<file>:<json-pointer>: error[<code>]: <message>
  hint: <how to fix it>
```

Example:

```
.spillway/project.json:/workspace/up/0: error[schema_violation]: must not be empty (rule: minLength 1)
  hint: the first item is the program to run, e.g. ["podman", "compose", "up"]
.spillway/project.json:/tests: error[schema_violation]: missing required field "unit", because conventions/unit-tests is enabled
  hint: declare the unit test tool, or disable the convention
.spillway/project.json:/runs/env/API_TOKEN: warning[secret_suspected]: looks like a secret (value "ghp_…", 40 characters)
  hint: remove it; secrets are supplied by the runner, never committed
```

- The pointer is `""` (written `/`) for the whole document. For TOML files the line number is
  added when known: `<file>:<line>:<json-pointer>: ...`.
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
`project_name_mismatch`, `command_not_found`, `engine_incompatible`, `file_not_found`,
`unknown_agent`, `unknown_convention`; warnings `command_unverified`, `secret_suspected`.
Codes are stable; messages may change.

## Migration rules

- `schema_version` is an integer tied to the Spillway version: each Spillway release reads and
  writes **exactly one** schema version, listed in its release notes. Because the schema is
  strict (`additionalProperties: false`), **any** change to the schema, even adding an optional
  field, bumps `schema_version`.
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
- JSON and TOML forms of the same definition give the same result and the same pointers; a TOML
  date is refused.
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
- `check` runs as the pre-commit hook and blocks a commit with an invalid definition.

## Open questions

- **File name and format** (`.spillway/project.json` or `.spillway/project.toml`): to decide
  (option table above).
- **Agent catalog**: valid keys of `agents` and `conventions`, meaning of an absent key, the
  final names of the `unit-tests` / `e2e-tests` conventions and their `if`/`then` rules.
- **Container engine requirement.** Decided 2026-12-21: the engine is chosen **per
  environment**, a project does not choose it. Still open: whether `container.engine` stays as
  a compatibility requirement (`any` by default, so the project only runs on environments whose
  engine matches) or is replaced by required capabilities, and how overflow checks it (see
  `specs/spec-container-engine.md`).
- **Workspace commands vs. "only in a container"**: `workspace.up` usually *starts* containers,
  so it runs on the environment under the agent account (per the `spillway-env` contract), not
  inside one. Either the rule "declared commands only run in a container" excludes workspace
  commands (and their human approval covers it), or they run in a helper container with access
  to the engine. To decide.
- **`workspace.down` when `up` is declared**: optional in this draft (`spillway-env` already
  removes leftover `ws-<slug>-*` containers, volumes and networks). Make it mandatory?
- **Default and maximum `timeout_seconds`**: the environment's default and cap are not set yet.
- **`runs` section**: the runq spec confirms, moves or drops it.
- **Minimum Spillway version**: lives in the lock file (`spec-spillway-project.md`), not here;
  to confirm when that spec lands.

## Out of scope

- The lock file, managed files and the `spillway-project` commands other than what `check` and
  `upgrade` do with the definition (`spec-spillway-project.md`).
- The agent catalog and its activation rules.
- The brief prompt's wording beyond "generated from the schema", and the guided creation UI.
- How commands are run (container, approval flow): `spillway-env` and runner specs.
