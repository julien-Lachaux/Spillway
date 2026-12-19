# Spec: model routing from the attempt journal

Date: 2026-12-19. Requested by the operator. Status: **draft, to be validated** (see "Open
questions"). Area: Rust workspace (not created yet, see "Prerequisites").

It replaces the dedicated evaluation drafted earlier the same day (frozen case packs run on
every model), **dropped by the operator**: it would spend tokens to produce figures that real
work produces for free.

## Why

The rotation policy (2026-12-01) sorts models in tiers from public benchmarks and says our own
measurements must move them. Those measurements already have a home: the attempt journal
(`spillway-orchestrator log`, spec "spillway-log"), one record per attempt of an agent on a
real task.

Operator's decision (2026-12-19): no separate evaluation. Spillway **monitors real work** and
derives from it:

1. a **follow-up table**: for each kind of task and each model, did it succeed, after how many
   back-and-forths, did the task have to move up to a stronger model, how many tokens;
2. an **optimised routing matrix**: for each kind of task, the models to try, in order;
3. recomputed **continuously**, since new attempts arrive every day, at **no token cost**.

## Architecture

```mermaid
flowchart TD
  subgraph writers["Writers (one per event)"]
    W["Session wrapper<br/>(orchestrator)"]
    R["Reviewer<br/>(Claude or operator)"]
  end

  subgraph state["State on the machine that runs the orchestrator"]
    J[("Attempt journal<br/>attempts.jsonl<br/>append-only")]
    P["Routing policy<br/>routing.toml<br/>operator only"]
    O["Pins<br/>operator only"]
  end

  subgraph derive["Derived at read time, nothing stored but a cache"]
    C["Task chains<br/>attempts of one task, in order"]
    S["Cell statistics<br/>agent x language x level x model"]
    M["Routing matrix<br/>ordered models per cell"]
  end

  subgraph readers["Readers"]
    T["Follow-up table<br/>log stats / routing show"]
    K["Model chooser<br/>routing pick"]
    A["Desktop application<br/>(later)"]
  end

  W -- "start, finish" --> J
  R -- "review" --> J
  J --> C --> S --> M
  P -- "allowed models, floors, quotas" --> M
  O -- "forced order" --> M
  S --> T
  M --> T
  M --> K
  M --> A
  K -- "chosen model and reason" --> W
```

The loop: the chooser picks a model from the matrix, the wrapper runs the attempt and writes
its outcome, the next read of the matrix takes it into account. No daemon, no scheduled job:
the matrix is a **pure function** of (journal, policy, pins, current date).

| Component | Role | Writes |
| --- | --- | --- |
| Session wrapper | starts and ends an attempt, records tests, tokens, duration | `start`, `finish` |
| Reviewer | records each review verdict | `review` |
| Attempt journal | the only source of truth, append-only | |
| Routing policy | hard limits set by the operator: which models may serve which cell | |
| Task chains | groups the attempts of one task, in order, with the escalations | |
| Cell statistics | per (cell, model): success, back-and-forths, cost | |
| Routing matrix | per cell: ordered list of models, each with a status and a reason | |
| Chooser | answers "which model for this task now?" | the reason, in `start` |

## Vocabulary

- **Attempt**: one agent session of one model on one task (journal spec).
- **Task chain**: all the attempts of the same task, in order. A chain succeeds when one
  attempt is accepted in review; it holds the retries and the escalations before that.
- **Cell**: `agent x language x level`. Example: `dev-back x typescript x N2`.
- **Back-and-forth**: a review round that asked for changes, or a retry after red tests.
- **Escalation**: the task moved to a stronger model after failures.

## Journal: what is added to the "spillway-log" spec

The journal spec is not implemented yet: these are amendments to its first task, not a
migration.

| Field | On | Why |
| --- | --- | --- |
| `--agent <agent>` | `start` | routing is per agent role (see the list below) |
| `--language <id>` | `start` | "is it good in TypeScript when I am in a TypeScript project"; value taken from the project definition, `none` when the task has no language |
| `--escalated-from <attempt-id>` | `start` | links the attempts of a chain: which model failed before this one |
| `--picked-by matrix\|fallback\|exploration\|pin\|operator` | `start` | why this model was chosen; needed to read the figures honestly |
| duration | `finish` | computed from the `start` and `finish` timestamps, not passed |
| `--tokens-in`, `--tokens-out` | `finish` | become **required** when the runner reports them; `unknown` is explicit, never 0 |
| `--outcome done\|gave-up\|quota\|error` | `finish` | an attempt cut by a quota or a crash is not a failure of the model |
| review rounds | `review` | every `review` event is kept and counted (the journal spec only kept the last) |

- `--agent` values: `project-lead`, `lead-architect`, `dev-back`, `dev-front`, `qa-back`,
  `qa-front`, `fixer`, `review-code`, `review-pr`, `review-security` (list set by the operator,
  2026-12-19; starting point of the agent catalogue). The task `--type` of the journal spec
  stays, for the rotation policy's floors.
- `--language` is a free identifier validated by pattern (`typescript`, `rust`, `bash`, ...).
  Spillway keeps no list of languages and depends on none.
- Reviews are attempts too: a review by a Claude model is recorded with `--agent review-*`,
  so the table also shows what reviews cost. Reviews are **not routed** by the matrix (decision:
  reviews stay with Claude).

## Cell statistics

For each (cell, model), over a **sliding window** (default: the last 60 days, and at most the
last 50 attempts), ignoring attempts whose outcome is `quota` or `error`:

| Figure | Definition |
| --- | --- |
| attempts | finished attempts in the window |
| success rate | attempts accepted in review without escalation / attempts, with its confidence interval (Wilson, 95 %) |
| first-pass rate | attempts accepted with tests green first time and no review round asking for changes / attempts |
| back-and-forths | mean number per attempt |
| escalations | share of attempts that ended in an escalation |
| tokens per attempt | median of input + output; `unknown` values left out and counted |
| **cost per success** | total tokens spent by this model in the cell / number of successes: failed attempts are paid for by the successful ones |
| quota share per success | cost per success / daily free quota of the model (from the policy file) |
| review load per success | review rounds / number of successes: Claude's time is scarce too |
| unavailability | attempts ended by `quota` / all attempts started |

The model identifier includes its version (`provider/model@version`): a new version starts
with no figures of its own and is treated as described under "Not enough data".

## Routing matrix

For each cell, the matrix is an ordered list of models with, for each, a status and the
figures that justify its place.

**Step 1, allowed set (never widened by measurements).** From the policy file: the models the
operator allows for this level and task type, with the policy's hard rules:

- floors per task type and guards that raise the level (rotation policy, sections 1 and 3);
- N4 cells keep their own restricted set and their human validation;
- Claude models are never in a routed cell;
- no descent: a model outside the allowed set is never picked, whatever its figures.

**Step 2, measured models.** A model is `measured` in a cell when it has at least `min_attempts`
(default 10) in the window. Measured models are ordered by **quota share per success**, lowest
first. A measured model whose success rate is below `min_success` (default 0.5, upper bound of
the interval) is `benched`: kept in the table, removed from the order.

**Step 3, not enough data.** A model under `min_attempts` is `learning`. It keeps the place the
static policy gives it (tier order), after the measured models that beat the cell's median,
before the others. A cell with no measured model is exactly the static policy: day one
behaves as today.

**Step 4, exploration.** Without it the matrix freezes: a model that is never picked never gets
figures, and a benched model never comes back. One pick in `explore_every` (default 10) in a
cell goes to the allowed model with the fewest attempts in the window, `benched` ones
included. Never at N4. The attempt is marked `--picked-by exploration`.

**Step 5, stability.** Two measured models swap places only when the difference exceeds
`swap_margin` (default 15 %) or their intervals do not overlap: no flapping on noise.

**Step 6, pins.** The operator can force the order of a cell or exclude a model from it
(`routing pin`), with a reason and an optional end date. A pin wins over steps 2 to 5, never
over step 1.

**Borrowing figures.** When a cell is `learning` for a model, the table also shows that model's
figures for the same agent and language at the neighbouring levels, as a hint for the
operator. They are not used for ordering.

### What "real time" means

The matrix is recomputed when it is read, from the journal as it is at that moment, and
cached until the journal, the policy or the pins change. Every pick therefore uses every
attempt recorded so far. Changes of order are not events of their own: `routing history`
replays the journal to show when and why a cell changed.

### Known limits of measuring on real work

- **Tasks differ.** Two models never get the same task. Comparing inside one cell (same agent,
  language and level) limits the bias but does not remove it. A wrong level given by the
  planner pollutes the cell.
- **Selection bias.** The matrix sends more tasks to the model it prefers; exploration is what
  keeps the others measured.
- **Slow cells.** A cell that sees two tasks a month never leaves the static policy. That is
  the correct behaviour, not a defect.
- **Small numbers.** With 10 attempts only large gaps are visible. The stability rule exists so
  that small gaps do not move anything.

## Interface

```bash
# Follow-up table (extends `log stats` of the journal spec)
spillway-orchestrator log stats [--agent <a>] [--language <l>] [--level N2] [--model <m>] \
       [--since YYYY-MM-DD] [--json]
spillway-orchestrator log chain <task-id> [--json]      # attempts of one task, in order

# Routing matrix
spillway-orchestrator routing show [--agent <a>] [--language <l>] [--level N2] [--json]
spillway-orchestrator routing explain --agent <a> --language <l> --level <N> [--json]
spillway-orchestrator routing history --agent <a> --language <l> --level <N> [--since ...]
spillway-orchestrator routing check                     # validate the policy file and the pins

# Chooser
spillway-orchestrator routing pick --agent <a> --language <l> --level <N> --type <type> \
       [--exclude <model>,...] [--json]

# Operator's overrides
spillway-orchestrator routing pin --agent <a> --language <l> --level <N> \
       (--order <m1,m2,...> | --exclude <model>) --reason <text> [--until YYYY-MM-DD]
spillway-orchestrator routing unpin <pin-id>
```

- `routing pick` prints one model identifier on stdout and the reason on stderr (`matrix`,
  `fallback`, `exploration`, `pin`). `--exclude` carries the models that are out of quota or
  already failed on this task. Exit code `4` when no allowed model is left: the task waits
  (policy: blocking, never a descent).
- `routing pick` does not know quotas by itself in the first version: the caller passes the
  exhausted models. Tracking quotas is the orchestrator's job.
- `routing explain` prints, for one cell, each model with its status, its figures, the rule
  that placed it and what would change its place ("3 more attempts to be measured").
- Human output: plain tables with text headers, one row per model, statuses in words
  (`measured`, `learning`, `benched`, `pinned`), nothing carried by colour or symbols alone,
  numbers with their unit and their sample size. `--json` on every reading command.
- Exit codes: `0` ok, `2` invalid input (nothing written), `4` no model available, `1` internal
  error.

## Files

| File | Owner | Content |
| --- | --- | --- |
| `~/.local/state/spillway/attempts.jsonl` | writers | the journal (journal spec) |
| `~/.config/spillway/routing.toml` | operator | models, tiers, daily quotas, allowed sets per level, floors per type, parameters (`min_attempts`, `min_success`, `explore_every`, `swap_margin`, window) |
| `~/.local/state/spillway/routing-pins.jsonl` | operator, through `routing pin` | pins, append-only (an `unpin` is an event) |
| `~/.cache/spillway/routing-matrix.json` | derived | cache, safe to delete |

`routing.toml` is the machine-readable form of the rotation policy, which is prose today. It
is validated (`routing check`): unknown model, empty allowed set, Claude model in a routed
cell, parameter out of range are errors.

## Security

- **The journal now steers the work**, so its integrity matters more than when it was only a
  measure. `start` and `finish` are written by the session wrapper, `review` by the reviewer or
  the operator, never by the agent that did the task. Once agents run in containers they have
  no access to the journal, the policy or the pins.
- **Measurements never widen the policy.** Step 1 is applied last as well as first: `pick`
  re-checks the allowed set before answering, so a corrupted cache or journal cannot route an
  N4 task to a weak model or any task to a model the operator did not allow.
- **Until agents are contained**, a process of the shared account can append to the journal.
  Mitigations: files in mode `600`, `routing explain` shows the attempts behind each figure,
  and a model cannot gain a cell it is not allowed in.
- `routing.toml` and the pins are the operator's: on a remote environment they belong with the
  root-owned configuration (open question 2).
- Values that may come from a model's output (`--task`, `--language`, `--agent`, the reason of
  a pin) are validated by pattern and length, never passed to a shell, and escaped when
  printed (no terminal control characters in tables).
- Metadata only: no prompt, no code, no key in the journal or the matrix. Repository names of
  private projects stay in the state files, never in examples or tests of this repository.

## Tests expected

- **Unit**: chain building (order, escalation links, orphan `--escalated-from`), each figure of
  the cell statistics on fixed data (including `unknown` tokens, `quota` and `error` outcomes,
  window by date and by count), Wilson interval, each step of the matrix (allowed set,
  `measured`, `benched`, `learning` placement, exploration cadence and its N4 exclusion,
  stability margin, pins and their expiry), policy validation (every refusal), cache
  invalidation, escaping of printed values.
- **Property tests** on the matrix: never a model outside the allowed set, never a Claude model,
  same inputs give the same output, a cell without data equals the static policy.
- **End to end** (integration tests that start the binary, on a throwaway state folder): a
  scripted history of `start`, `finish`, `review` then `log stats`, `log chain`,
  `routing show`, `routing explain`, `routing pick` (each reason), `--exclude` down to exit
  code `4`, `pin` then `unpin`, invalid policy refused by `routing check`, `--json` conforms
  to its schema, concurrent `start` while `routing pick` reads.
- `cargo clippy -- -D warnings` and `cargo fmt --check` clean.

## Out of scope for the first version

- A dedicated evaluation on reference cases (dropped, see the top of this spec).
- Routing of reviews (they stay with Claude) and automatic changes of the allowed sets.
- Quota tracking inside the chooser.
- Merging journals of several machines (open question 1).
- The desktop application view (the JSON outputs are designed for it).

## Prerequisites

- The Cargo workspace and the release CI (not in the repository yet).
- The journal's first task (`start`, `finish`, `review`, `show`), with the amendments above.
- A way to fill the journal before the orchestrator exists: by the operator or by the agent
  launcher, as the journal spec already says.

## Task breakdown

To be done together once this spec is validated. Natural cuts: journal with the new fields;
task chains and cell statistics; policy file and its validation; matrix (steps 1 to 6);
`routing` commands and the chooser; documentation.

## Open questions

1. **Several machines.** The orchestrator can run on the workstation or on an environment, per
   project. One journal per machine means one matrix per machine. Merge the journals on the
   workstation (collected through `spillway-env`), or accept a matrix per machine at first?
2. **Where `routing.toml` and the pins live on a remote environment**: with the root-owned
   configuration (agents cannot change the policy) or in the operator's home.
3. **Automatic moves.** Until now the rotation policy was changed by the operator. Here the
   order inside the allowed set changes by itself. Confirm that this is what is wanted, and
   that the allowed sets themselves (tiers per level) stay manual.
4. **What "optimised" optimises**: quota share per success (proposed, quota is the scarce
   resource), or success rate first.
5. **Exploration**: one pick in ten (proposed) spends real tasks on less proven models. Accept,
   lower, or reserve to N1 and N2?
6. **Granularity of the language**: one value per project, or per task in a project with
   several languages.
