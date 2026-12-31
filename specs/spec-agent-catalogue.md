# Spec: the agent catalogue and its activation rules

Date: 2026-12-22. Status: **accepted** (2026-12-23, operator: the recommendations below). Area: `spillway-project` (managed files) and a shared
library; scope `project`. Related: [`spec-project-definition.md`](spec-project-definition.md),
[`spec-spillway-project.md`](spec-spillway-project.md),
[`spec-model-routing.md`](spec-model-routing.md).

## Why

Decisions this spec implements and does not reopen:

- Spillway carries the method (specialised agents, among them unit and end-to-end tests, and base
  conventions such as "tests must be written"); each agent and convention is enabled per project.
- The project definition describes **facts**; Spillway **deduces** the agents from them with
  deterministic, reproducible, tested rules. A model never picks the agents.
- A project may add an overlay without editing the provided files (one file per agent, that the
  provided definition asks the agent to read; `sync` never touches it).
- No agent presupposes a project technology. No agent definition names a model: the matrix picks.
- One agent per workspace.

## The provided agents

The list is the operator's (2026-12-19, plus `review-release` on 2026-12-22); it is also the list
`routing.toml` and `spillway-log` accept.

| Key | Mission | Writes code | Activation (no override) |
| --- | --- | --- | --- |
| `project-lead` | splits the work into tasks, writes briefs, sets agent, language and level | no (briefs only) | always |
| `lead-architect` | design choices, contracts between parts | specs only | always |
| `dev-back` | code outside the user interface | yes | back side (below) |
| `dev-front` | user interface code | yes | front side (below) |
| `qa-back` | unit and integration tests of the back side | tests | back side, and testing on |
| `qa-front` | tests of the interface, end to end included | tests | front side, and testing on |
| `fixer` | fixes a red run or a refused review | yes | always |
| `review-code` | reviews the changes of a task | no | always |
| `review-pr` | reviews a pull request as a whole | no | `project.remote` is declared |
| `review-security` | security review | no | always |
| `review-accessibility` | accessibility review of the interface | no | front side (below) |
| `review-release` | last review before a release | no | `project.remote` is declared |

"Writes code: no" is enforced by the tool list in the definition's front matter (read and search
tools, no edit tool). A reviewer that can run commands can still write through them: real
read-only access needs the isolation of the hostile-agent spec.

`project-lead`'s definition carries the brief writer's rule of 2026-12-19: it never chooses the
highest level on its own; it writes why the task is critical, the task waits for approval, and it
never writes the approval.

There is no triage agent: triage is part of `project-lead`'s mission.

## The fact the rules need

The definition has no fact that tells a user interface from a service. A language does not tell
it (one language serves both sides), and Spillway must not guess from a tool name. Optional
field, added to schema version 1 while it is a draft:

```toml
[project]
# Parts of the project: "ui" (screens a person uses), "service" (network API or background
# process), "library", "cli". One or more, or "to-be-decided".
surfaces = ["ui", "service"]
```

- **front side** = `surfaces` contains `ui`, or `surfaces` is unknown;
- **back side** = `surfaces` contains `service`, `library` or `cli`, or `surfaces` is unknown.

**Unknown** means absent or `"to-be-decided"`. Unknown enables both sides: an agent too many costs
nothing until a task is given to it, a missing one blocks work.

## Conventions

| Key | Meaning | Active without override |
| --- | --- | --- |
| `unit-tests` | a change comes with its unit tests | `tests.unit` is declared |
| `e2e-tests` | a user-visible change comes with its end-to-end tests | `tests.e2e` is declared, and `workspace.up` or `workspace.containers` |

These keep the provisional keys of the schema and make them final. An absent key never makes a
field mandatory, so the schema's `if`/`then` rules (which fire only on `enabled = true`) stay as
they are.

**Testing on** = at least one convention is active. So `qa-back` and `qa-front` follow the
conventions, including one forced on by the project.

## Deduction

A pure function, in one library used by every caller:

```
catalogue(version) + definition  ->  [ { key, kind: agent|convention, active, reason, overlay? } ]
```

Order of precedence, for each key:

1. `agents.<key>.enabled` / `conventions.<key>.enabled` when written: it wins.
2. Otherwise the activation rule.

Conventions are resolved first, then the agents. No other input: no environment, no model, no
repository content, no clock. Output is sorted by key; the same inputs give the same bytes.
`reason` is one stable sentence (`override: disabled`, `surfaces includes ui`, `surfaces unknown`,
`no test convention active`…).

Checks:

- A key the catalogue does not know: `unknown_agent` / `unknown_convention` (errors, as the
  definition spec says).
- Warnings (`agent_dependency`): a convention active while every agent that writes its tests is
  disabled; code-writing agents active while `review-code` is disabled; `project-lead` disabled
  (nothing can split work or write a brief). Disabling stays allowed.
- A task for an inactive agent is refused by the orchestrator (`agent_inactive`), never given to
  another one.

## Place in the managed files

| Path | Kind | Content |
| --- | --- | --- |
| `.spillway/agents/<key>.md` | `agent-definition` | one per provided agent |
| `.spillway/agent-instructions.md` | `agent-instructions` | what every agent follows, conventions included, each under its key |

- Every release embeds these files; they replace today's placeholders.
- **All** definitions are written, active or not, so that the managed set stays the embedded set
  of the pinned version and `check` compares it as today. Activation is applied by whoever starts
  an agent. `.spillway/agent-instructions.md` says to start no inactive agent.
- They were in `.claude/agents/spillway-<key>.md` until 2026-12-28, a folder of one engine. `upgrade` moves
  them; until a project has done it, whoever reads a definition falls back to the former place. No copy is
  left in `.claude/`.
- A definition holds: front matter (name, description, tools; **no model**), the mission, its
  limits, the conventions it must apply, and the overlay instruction.
- The rules are code in the library, versioned with Spillway: a project gets new rules only by
  `upgrade`, in a reviewed diff.

`spillway-project agents [--json] [--rev <commit>]` prints the deduction for the project (read
only, offline, never writes). `check` runs the same function for the errors and warnings above.

## Overlay

- File: the path in `agents.<key>.overlay` / `conventions.<key>.overlay`; default
  `.spillway/overlays/<key>.md`, used when it exists. A declared path that does not exist is
  `file_not_found` (already in the definition spec).
- The provided definition says: read the project's overlay for this agent, if any, after these
  instructions; it adds project rules, and it cannot lift a limit written here.
- UTF-8 text, at most 32 KiB (`overlay_too_large`).
- Never a managed file, never listed in the lock, never touched by `sync` or `upgrade`.
- An overlay for an inactive agent gives the warning `overlay_unused`.
- **Handed over by `spillway-env`**, never left to the agent to find: the shared instructions, the
  definition without its front matter and the overlay, in this order, read on the default base branch when the
  session starts. The provider's command takes them as a file (`{instructions}`), or they come before the
  brief. A declared overlay that is missing or unreadable refuses the start.
- To verify in practice (already asked on 2026-12-22): that models do read it. The end-to-end
  check is a marker instruction in an overlay that the agent's output must show.

## Security

- An overlay and a definition are instructions to a model: a change to them is a change of
  behaviour, reviewed like code. A reviewing agent reads the definition, the overlay and the
  instructions **from the base branch**, never from the branch under review, so a change cannot
  instruct its own reviewer. Changes under `.spillway/` and `.claude/` are always shown to the
  operator in the review result.
- "It cannot lift a limit" is an instruction to a model, not an enforcement: tool lists and
  isolation enforce.
- The deduction reads untrusted input (the definition): same size limits and strict schema as
  validation; no path outside the repository, no symbolic link followed out of it.

## Tests expected

Unit, table of cases (definition → active agents and conventions). "Always" = `project-lead`,
`lead-architect`, `fixer`, `review-code`, `review-security`.

`review-accessibility` is also active in every case with a front side (cases 1, 2, 4, 5, 6).

| Case | Definition | Expected active |
| --- | --- | --- |
| 1 | minimal (languages, name) | always, `dev-back`, `dev-front` |
| 2 | case 1 + `remote` | case 1, `review-pr`, `review-release` |
| 3 | `surfaces=["library"]`, `tests.unit` | always, `dev-back`, `qa-back`, `unit-tests` |
| 4 | `surfaces=["ui"]`, `tests.unit`, `tests.e2e`, `workspace.up` | always, `dev-front`, `qa-front`, both conventions |
| 5 | `surfaces=["ui","service"]`, `tests.unit` | always, both `dev-*`, both `qa-*`, `unit-tests` |
| 6 | `surfaces="to-be-decided"`, `tests.unit` | as case 5 |
| 7 | `tests.e2e` without `workspace.up` nor `workspace.containers` | `e2e-tests` inactive |
| 8 | case 3 + `conventions.unit-tests.enabled=false` | `qa-back` and `unit-tests` inactive |
| 9 | case 4 + `agents.dev-front.enabled=false` | `dev-front` inactive, `qa-front` still active |
| 10 | case 3 + `agents.dev-front.enabled=true` | `dev-front` active (override) |
| 11 | `agents.unknown-one` | error `unknown_agent` |
| 12 | `agents.review-code.enabled=false` | warning `agent_dependency` |

Also: same input, same bytes, whatever the order of tables in the file; changing `languages` never
changes the result; every catalogue key has one definition file and is in `AGENT_ROLES` (and the
reverse); no definition has a `model` key, names a language or a test tool (word list), or gives
an edit tool to a role that writes no code.

End to end, on the built binary: `agents` and `agents --json` on cases 1, 4, 11; `check` shows the
warnings and exits 0, the unknown key exits 1; `sync` leaves an overlay untouched; `agents --rev`
reads the commit, not the working tree.

## Out of scope

The wording of each definition (a task of its own), the reaction rules, which say when an
agent starts and never activate one ([spec-rules.md](spec-rules.md)), the orchestrator (its own spec), containerised agents.

## Operator's decisions of 2026-12-23

1. The optional field `project.surfaces` is added to the definition schema.
2. No triage agent. `review-accessibility` is added, active on the front side, also in the roles of
   `routing.toml` and of the journal.
3. Every definition is written, inactive ones included (first version).
4. A declared test tool turns its convention on; a project turns it off explicitly.
