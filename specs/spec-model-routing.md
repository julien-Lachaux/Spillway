# Spec: model matrix and routing, corrected from the attempt journal

Date: 2026-12-19. Requested by the operator. Status: **matrix validated by the operator
(2026-12-19)**, open questions settled by the operator on 2026-12-22 (see "Decisions of
2026-12-22"). Area: Rust workspace. The journal is its own binary, `spillway-log` (2026-12-21).

Two earlier drafts of the same day are dropped: a dedicated evaluation on reference cases
(token cost not worth the gain) and a matrix reordering itself at every read (replaced by a
weekly proposal the operator validates).

## Why

Every task of a project goes to the cheapest model that can do it well, and the strongest
models are kept for what needs them. The operator's decisions (2026-12-19):

1. A **model matrix**: models grouped in **levels** of competence. A task has a difficulty
   level; it goes to a model of that level.
2. The **initial matrix** comes from public benchmark scores.
3. **Real work corrects it**: the attempt journal records, for each task, the model, the
   back-and-forths, the escalations and the tokens. Once a week a job re-reads the week's
   journal and **proposes** changes. The operator decides. No token is spent on measuring.
4. **Anthropic models** are the top level. Outside Spillway's own repository, using one
   requires the operator's validation, asked **when the brief is written**, except for the agent
   roles that use it by default (orchestration and the last review before a release). Spillway
   itself is developed with Anthropic models by default.

## Architecture

```mermaid
flowchart TD
  subgraph operator["Operator"]
    V["Validates:<br/>level 5 on a brief,<br/>matrix changes"]
  end

  subgraph config["Configuration (operator only)"]
    P["Model matrix<br/>routing.toml"]
  end

  subgraph run["For each task"]
    B["Brief writer<br/>sets agent, language, level"]
    K["Chooser<br/>routing pick"]
    W["Session wrapper<br/>runs the agent"]
    R["Reviewer"]
  end

  J[("Attempt journal<br/>attempts.jsonl<br/>append-only")]

  subgraph weekly["Once a week, no model call"]
    S["Statistics<br/>agent x language x level x model"]
    Q["Proposal report<br/>routing review"]
  end

  T["Follow-up table<br/>log stats / routing show"]

  B -- "level 5 asked" --> V
  V -- "approval reference" --> B
  B --> K
  P --> K
  K -- "model, reason" --> W
  W -- "start, finish" --> J
  R -- "review" --> J
  W -- "failure: escalate" --> K
  J --> S --> Q
  P --> Q
  Q -- "proposed changes" --> V
  V -- "edits" --> P
  S --> T
  P --> T
```

Two loops. The fast one, per task: brief, pick, run, record, escalate on failure. The slow
one, weekly: statistics, proposal, operator's decision, edited matrix. Nothing changes the
matrix but the operator.

## The matrix

### Levels

| Level | Meaning | Who may be picked |
| --- | --- | --- |
| 1 | trivial: checked at a glance, no risk | level 1 models |
| 2 | standard: one module, well specified, covered by tests | level 2 models |
| 3 | complex: several modules or local design choices | level 3 models |
| 4 | hard: unclear cause, cross-cutting change, long task | level 4 models |
| 5 | critical: architecture, security, data, infrastructure | Anthropic models, **on validation** |

Five levels replace the four difficulty levels (N1 to N4) of the rotation policy of
2026-12-01. The number of levels is not fixed in the code: it is whatever the matrix file
declares.

### Two lanes

- **Agent lane**: the model works as an agent (many requests per task). This is the default.
- **Single-request lane**: the work fits in one call (reviewing a whole diff, splitting a
  feature into tasks, drafting a brief). It exists because some accesses allow very few
  requests per day but large ones.

### Initial content (validated 2026-12-19, changed 2026-12-28)

Scores: Artificial Analysis Coding Agent Index v1.1 (agent systems on development tasks), read
on 2026-12-19. Each score was obtained in its vendor's own tool, so gaps under 5 points mean
nothing. "none" means the model is absent from that index and was placed from its code
generation score.

| Level | Model | Access | Kind | Score |
| --- | --- | --- | --- | --- |
| 5 | Claude Fable 5.2 | Anthropic | subscription, on validation | none |
| 5 | Claude Opus 5.6 | Anthropic | subscription, on validation | none |
| 5 | Claude Sonnet 5.6 | Anthropic | subscription, on validation | none |
| 4 | Kimi K3.1 Pro | NVIDIA | free | 48.6 |
| 3 | Nemotron 3 Ultra | NVIDIA | free | none |
| 3 | Mistral 5 Flash | Mistral | subscription, suspended | 43.1 |
| 3 | Mistral Large 4 | Mistral | subscription, suspended | 40.6 |
| 2 | Mistral 5 Nano | Mistral | subscription, suspended | 31.3 |
| 2 | GLM-5.3-Flash | NVIDIA | free | 36.8 |
| 2 | Step 5 Preview | NVIDIA | free | 35.8 |
| 1 | Gemini 3.5 Flash-Lite | Google | free | none |
| 1 | Gemini 3.1 Flash-Lite | Google | free | none |
| 1 | Nemotron 3.5 Super | NVIDIA | free | none |

Operator decisions of 2026-12-28: the Mistral models are suspended until further notice, so they
stay out of `routing.toml`; Nemotron 3 Ultra moves from level 1 to level 3, which had no model left; Nemotron 3.5
Super enters at level 1.

Single-request lane: Gemini 4 Hydrogen (52.3), Gemini 3.8 Flash, Gemini 3.6 Flash, Gemini
Helium (free, about 20 requests a day each).

Outside the matrix, waiting for figures from real use: Qwen4 35B, MiniMax M3.1 Flash. Local models are out of
the system for now (operator's decision).

This table is the operator's data, shown here as the first content of the matrix file. It
does not belong in the code: the binaries name no model and no provider.

### Rules of the pick

1. **Level.** The task's level comes from the brief. Guards can only raise it (rotation
   policy: infrastructure, secrets, authentication, migrations, deployment).
2. **Inside a level**, order by kind of access: **free first, then subscription**
   (2026-12-22). Inside a kind, the order written in the file.
3. **Unavailable** (quota exhausted, rate limit, provider unreachable): next model of the
   level. Subscription quotas are not estimated: the journal counts the tokens used.
4. **Level exhausted: go up**, one level at a time, up to the highest level that needs no
   validation. **Never down.**
5. **Level 5** is picked only with an approval reference recorded on the task, or when the
   project or the task's agent role uses level 5 by default. Without it, a level 5 task
   waits; it is never silently given to level 4.
6. **Nothing left**: the task waits for a quota reset or the operator.
7. **Escalation on failure**: after `max_failures` (default 2: red tests or a refused review),
   the task moves up one level, under the same rules, validation included.

### Validation of level 5

- The brief writer cannot choose level 5 alone. When it judges a task critical, it writes the
  reason in the brief and the task stays `awaiting-approval`.
- The operator approves or lowers the level (in the desktop interface: `task.approve` or
  `task.lower-level`). The approval is recorded in the journal (`log approve`), with who approved
  and when; `routing pick` requires its identifier. For the tasks of a remote orchestrator, the
  operator account records it (`spec-orchestrator.md`).
- **An approval is bound to the repository and the task** (operator decision, 2026-12-23), and
  stays valid for new attempts of that task without asking again. One recorded without a
  repository is read and approves nothing.
- A project can be declared `default_level_5 = true` in the matrix file (Spillway's own
  repository), and so can an agent role: by default `project-lead` and `review-release` (the
  last review before a release). Those tasks are picked at level 5 without a per-task
  approval, and the journal still says why.
- The instruction "ask for validation before using an Anthropic model" is part of the brief
  writer's agent definition, shipped as a managed file.

## Journal: what is added to the "spillway-log" spec

The journal spec is not implemented yet: these are amendments to its first task.

| Field | On | Why |
| --- | --- | --- |
| `--level 1..n` | `start` | replaces `N1..N4`; validated against the matrix file |
| `--agent <agent>` | `start` | figures per agent role |
| `--language <id>` | `start` | figures per language; from the project definition, `none` when the task has none |
| `--lane agent\|single` | `start` | the two lanes are never mixed in a figure |
| `--escalated-from <attempt-id>` | `start` | links the attempts of one task |
| `--picked-by matrix\|escalation\|fallback-up\|operator` | `start` | why this model |
| `--approval <approval-id>` | `start` | required when the model is level 5 and the project is not level 5 by default |
| duration | `finish` | computed from the timestamps |
| `--tokens-in`, `--tokens-out` | `finish` | required when the runner reports them; `unknown` is explicit, never 0 |
| `--outcome done\|gave-up\|quota\|error` | `finish` | a quota or a crash is not a failure of the model |
| every review round | `review` | all `review` events are kept and counted |
| `log approve --task <id> --repo <owner/repo> --level 5 --by <who>` | new | the operator's validation, returns an approval id |

- `--agent` values: `project-lead`, `lead-architect`, `dev-back`, `dev-front`, `qa-back`,
  `qa-front`, `fixer`, `review-code`, `review-pr`, `review-security` (list set by the operator,
  2026-12-19), `review-release` (2026-12-22), `review-accessibility` (2026-12-23).
- `--language` is set **per task** by the brief writer; a project with one language gives it
  from its definition. It is a free identifier validated by pattern. Spillway keeps no list of languages.
- `--trial` and `log trial-report` of the journal spec are removed: the trial of two models at
  one tier is replaced by the weekly review.

## Follow-up table

For each (agent, language, level, lane, model), over a period, ignoring attempts whose outcome
is `quota` or `error`:

| Figure | Definition |
| --- | --- |
| attempts | finished attempts |
| success rate | accepted in review without escalation / attempts, with its confidence interval (Wilson, 95 %) |
| first-pass rate | green tests first time and no review round asking for changes / attempts |
| back-and-forths | mean number per attempt (review rounds asking for changes, retries after red tests) |
| escalations | share of attempts that ended in an escalation |
| tokens per attempt | median of input + output; `unknown` left out and counted |
| cost per success | all tokens spent by the model in the cell / successes |
| unavailability | attempts ended by `quota` / attempts started |

A model identifier carries its version: a new version starts with no figures of its own.

## Weekly review

`spillway routing review` runs on the workstation and writes **one report for all
environments**. It collects each machine's journal through `spillway-env` over SSH, reads the
last 7 days and the figures of the last 8 weeks, and calls no model. Attempt identifiers are
unique across machines, so merging never counts an attempt twice. The report names the
environments it could not reach.

| Proposal | When |
| --- | --- |
| **move down** a model | success rate clearly under its level's floor (upper bound of the interval under `min_success`, default 0.5) with at least `min_attempts` (default 10) |
| **move up** a model | success rate clearly above the level's median and first-pass rate at least equal to the best model of the level above, over `min_attempts` |
| **reorder** inside a level and kind | cost per success differs by more than `swap_margin` (default 15 %) |
| **place** an unplaced model | it has `min_attempts` in a level it was tried at by the operator |
| **retire** a model | unavailability above `max_unavailable` (default 0.5), or no successful answer in the week |
| **raise a level's load** | tasks of a level waited more than `max_wait` for a quota |
| **nothing** | under `min_attempts`: reported as "not enough data", with the count |

- Each proposal shows its evidence: the figures, the number of attempts, and the list of
  attempt identifiers behind them.
- The report also shows what public benchmarks cannot: the same figures **per language and per
  agent**.
- The operator applies a proposal by editing `routing.toml`; `routing check` validates the
  file. There is no command that applies a proposal by itself.
- Scheduling: a weekly timer on the workstation. The report is written to
  the state directory, listed by `routing proposals`.

Implementation note (2026-12-22, task M6):

- `spillway-env journal export [--since YYYY-MM-DD]` (RPC `journal.export`, class **R**)
  returns `{"events":[...],"skipped":<unreadable lines>}`; no journal gives an empty list, and
  the contract number does not move. `--since` keeps or leaves out an attempt as a whole, by
  the day it started.
- The environments are SSH destinations given by `--env` and listed in `environments.toml`
  (mode 600; the list of the workstation is never copied as it is: `routing.toml` is pushed to
  environments and readable by agents. A remote orchestrator gets the entries the operator chose
  for it, see [spec-orchestrator.md](spec-orchestrator.md#a-remote-orchestrator)).
- What they return is untrusted: bounded in size and time, every event validated again.
- `spillway routing schedule install|remove|status` installs a systemd user timer.

See [docs/en/weekly-review.md](../docs/en/weekly-review.md).

Known limits: two models never get the same task, so only large gaps are meaningful; a level
that sees few tasks stays on its benchmark placement, which is the right behaviour.

## Interface

```bash
# Follow-up table (on the workstation, over the collected journals)
spillway-log stats [--agent <a>] [--language <l>] [--level 2] [--model <m>] \
       [--since YYYY-MM-DD] [--json]
spillway-log chain <task-id> [--json]      # attempts of one task, in order
spillway-log approve --task <task-id> --repo <owner/repo> --level <n> --by <who> [--reason <text>]

# Matrix
spillway routing show [--level <n>] [--lane agent|single] [--json]
spillway routing check
spillway-orchestrator routing pick --level <n> --lane agent|single --project <id> \
       [--agent <role>] [--task <id> --repo <owner/repo> --approval <id>] [--failures <n>] \
       [--exclude <model>,...] [--json]

# Weekly review
spillway routing review [--since YYYY-MM-DD] [--format table|markdown|json] [--env <dest>]...
spillway routing proposals [--json]
spillway routing schedule install|remove|status
```

- `routing pick` prints one model identifier on stdout and the reason on stderr.
  `--exclude` carries the models that are out of quota or already failed on this task: the
  chooser does not track quotas in the first version, the caller does.
- Exit codes: `0` ok, `2` invalid input (nothing written), `4` no model available (the task
  waits), `5` approval required and missing, `1` internal error.
- Human output: plain tables with text headers, one row per model, statuses in words, numbers
  with their unit and their sample size, nothing carried by colour or symbols alone, no cursor
  movement when the output is not a terminal. `--json` on every reading command.

## Files

| File | Owner | Content |
| --- | --- | --- |
| `routing.toml` (workstation, copied to environments) | operator | levels, models (identifier, provider, kind of access, lane, order), projects at level 5 by default, parameters |
| `~/.local/state/spillway/attempts.jsonl` | writers | the journal |
| `~/.local/state/spillway/routing-reviews/<date>.{md,json}` (workstation) | weekly job | proposal reports |

`routing.toml` is the machine-readable form of the rotation policy. `routing check` refuses:
an unknown level, a level 5 model without the validation flag, a model listed twice in a
lane, an empty level, a parameter out of range.

## Security

- **A model can never promote itself.** The matrix is changed by the operator only; the
  weekly job writes reports, never the matrix. The one `routing.toml` is edited on the
  workstation and copied to each environment, where it belongs with the root-owned
  configuration, readable by the agents and not writable. Until a root service can write it,
  the copy is writable by the agent account.
- **Level 5 is enforced by the chooser, not by the brief**: `pick` refuses without a recorded
  approval, whatever the brief says. A brief is model output and is not trusted on this.
- **The journal feeds the proposals**, so its integrity matters: `start` and `finish` are
  written by the session wrapper, `review` and `approve` by the reviewer or the operator, never
  by the agent that did the task. Until agents run in containers, a process of the shared
  account can append to the journal: files in mode `600`, and every proposal shows the
  attempts behind it so a forged series is visible.
- **Data leaves the machine, differently per provider.** Free trial APIs may record prompts
  and use them for training. The matrix file carries, per model, whether it may receive
  private code; a project declared private is never routed to a model without that flag.
- **Provider keys** stay in the environment's secret store, never in `routing.toml`, the
  journal or a report.
- Values that may come from a model's output (`--task`, `--language`, `--agent`, reasons) are
  validated by pattern and length, never passed to a shell, and escaped when printed.
- Metadata only in the journal and the reports: no prompt, no code, no key. Names of private
  repositories stay in the state files, never in examples or tests of this repository.

## Tests expected

- **Unit**: matrix parsing and every refusal of `routing check`; the pick (order by kind,
  exclusions, going up, never down, level 5 with and without approval, project at level 5 by
  default, both lanes, exit codes); chain building; each figure of the follow-up table on
  fixed data (`unknown` tokens, `quota` and `error` outcomes); Wilson interval; each proposal
  rule at, under and above its threshold; escaping of printed values.
- **Property tests** on the pick: never a model under the task's level, never a level 5 model
  without approval or default, same inputs give the same output.
- **End to end** (integration tests that start the binary, on a throwaway state folder): a
  scripted history of `start`, `finish`, `review`, `approve` then `log stats`, `log chain`,
  `routing show`, `routing pick` down to exit codes `4` and `5`, `routing review` in each
  format with at least one proposal of each kind, invalid matrix refused, `--json` conforms to
  its schema, concurrent `start` while `routing review` reads.
- `cargo clippy -- -D warnings` and `cargo fmt --check` clean.

## Out of scope for the first version

- A dedicated evaluation on reference cases, and automatic changes of the matrix.
- Quota tracking inside the chooser.
- Local models.
- The desktop application view (the JSON outputs are designed for it).

## Prerequisites

- The journal's first task (`start`, `finish`, `review`, `show`), with the amendments above.
- A way to fill the journal before the orchestrator exists: by the operator or by the agent
  launcher, as the journal spec already says.

## Task breakdown (proposal)

| # | Task | Type | Level |
| --- | --- | --- | --- |
| M1 | Matrix file: format, parsing, `routing check`, `routing show`, tests | code + tests | 2 |
| M2 | Journal with the new fields, `log approve`, `log chain`, tests (amends the journal's first task) | code + tests | 3 |
| M3 | Chooser: `routing pick`, rules 1 to 7, property tests | code + tests | 4 (it enforces level 5) |
| M4 | Follow-up table: statistics per cell, `log stats`, tests | code + tests | 3 |
| M5 | Weekly review: proposal rules, report formats, `routing proposals`, tests | code + tests | 3 |
| M6 | Journal collection over SSH, weekly timer on the workstation | code + tests | 2 |
| M7 | Brief writer's instruction: validation before level 5 (managed agent definition) | docs | 2 |
| M8 | User documentation (`docs/en/model-routing.md`) | docs | 2 |

M1 and M2 are independent; M3 needs both; M4 needs M2; M5 needs M1 and M4; M6 needs M5.
These tasks are in Spillway's repository, so they are done with level 5 models by default.

## Decisions of 2026-12-22 (operator)

1. One report for all environments, produced on the workstation from the collected journals.
2. One `routing.toml`, on the workstation, copied to the environments.
3. No quota estimate: on a quota error, take the next model; the journal counts tokens.
4. Level 5 by default per project and per agent role (`project-lead`, `review-release`).
5. One language per task.
6. `routing pick` in `spillway-orchestrator`; `routing show`, `check`, `review` and
   `proposals` in `spillway`; the logic in a shared library. The journal commands are in
   `spillway-log`.
7. Inside a level, free access first, then subscription.
8. A project is private unless `routing.toml` says `private = false` in `[projects.<id>]`. A
   private project only gets models with `private_code = true`.

## Choices made while building `routing pick` (operator confirmation pending)

1. **Level 5 by default** puts every task of the project or role at level 5, whatever level
   the brief says. If no level 5 model is left in the lane, the task waits.
2. **Going up into level 5.** A task under level 5 may go up into it only with that default
   or an approval of the task.
3. **Approval check.** `pick` reads the approval in the local journal and takes `--task` and
   `--repo` to match it. `--agent` gives the role, `--failures` applies rule 7.
4. Guards that raise a level (rule 1) stay with the brief writer: `pick` sees no code.
5. **No level above the highest**: failures leave a task there; the caller excludes the models
   that failed.

## Choices made while building `routing review` (operator confirmation pending)

1. **Unreviewed attempts** (`done`, not escalated) count as successes against a move down, and
   as failures for a move up, a placement or a cheaper cost.
2. **Level 5** is never the source or the target of a move or a placement.
3. **Move up** needs two models of the level with `min_attempts` (for the median) and one in
   the level above. "Clearly above" is the lower bound of the Wilson interval.
4. **Reorder** compares models of the same level, lane and access; the margin is a share of
   the dearer cost.
5. **Place** needs `min_attempts` picked by the operator and success of at least
   `min_success`; the lowest such level is proposed.
6. **Retire**: both tests need `min_attempts`; an answer is an outcome `done`.
7. **Raise load**: one wait over `max_wait_hours`, ended in the week, is enough.
8. `--since` moves the start of the figures; the week stays 7 days. `--file` names journals,
   so the matrix file of `review` is `--matrix`.

