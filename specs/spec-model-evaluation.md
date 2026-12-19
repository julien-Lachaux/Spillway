# Spec: model evaluation per task type (`spillway-orchestrator eval`)

Date: 2026-12-19. Requested by the operator. Status: **draft, to be validated** (see
"Open questions"). Area: Rust workspace (not created yet, see "Prerequisites").

## Why

The rotation policy (2026-12-01) ranks models in tiers from public benchmarks, and says that
our own measurements must move models between tiers. Today the only planned measurement is the
attempt journal (`spillway-orchestrator log`): it observes **real tasks**, so two models never
receive the same task, a new model has no data before it is trusted with real work, and a
bad candidate costs a real task.

This feature adds the controlled side: run **the same cases on every model**, per task type
and difficulty level, and report which models are the most relevant for each
(type x level). It covers the models already in the rotation and **candidates** that are not
in it yet (open-source models included), so a model is measured before it is admitted.

| | `log` (journal) | `eval` (this spec) |
| --- | --- | --- |
| Input | real tasks, one model each | fixed cases, every selected model |
| Answers | how does the rotation behave in production? | which model for which type x level? |
| Cost of a bad model | a real task fails | an eval run fails |

Both share the task types, the levels, the model identifier format and the report vocabulary,
so their figures can be read side by side.

## Principles

- **Spillway brings the method, the project brings the technology.** Spillway ships the case
  format, the runner and the report. It ships no language-specific case: a case declares its
  own container image and check command, exactly like a project definition declares its test
  command.
- **Provider-agnostic.** A model is any `provider/model@version` that the agent runner of the
  environment can reach. Nothing in the code names a provider.
- **Quota is the scarce resource** (zero budget): a run has a budget, stops cleanly when a
  quota is exhausted, and resumes later. It never starves real tasks.
- **Infrastructure failures are not model failures.** Quota exhausted, rate limit, provider
  unreachable, container engine error: the run is `skipped`, never `failed`.
- **The report proposes, the operator decides.** No command edits the rotation policy.

## Vocabulary

- **Case**: one task given to a model, with what is needed to judge the result.
- **Suite**: a folder of cases.
- **Run**: one execution of one case by one model (`case x model x repetition`).
- **Campaign**: a set of runs launched together (`eval run`), resumable.
- **Candidate**: a model evaluated without being in the rotation.

## Case format

A suite is a folder; each case is a sub-folder:

```
<suite>/
  suite.toml              # name, description, default image, default limits
  <case-id>/
    case.toml
    prompt.md             # the task, as the agent receives it
    fixture/              # starting state of the working tree (or a git ref, see below)
    checks/               # hidden from the agent: files copied in before the check
    rubric.md             # only for review-graded cases
```

```toml
# case.toml
v = 1
type = "tests"            # same list as `log`: planning, code, tests, refactor, docs,
                          # commit-message, debug, deploy, env-setup, misc
level = "N2"              # N1..N4
grading = "check"         # check | review | check+review

[fixture]
source = "dir"            # dir (the fixture/ folder) | git
# repo = "<url>"  ref = "<commit sha>"   # source = "git": full 40-char sha only

[agent]
timeout_s = 900

[check]                   # required when grading contains "check"
image = "docker.io/library/rust:1"   # falls back to suite.toml
command = ["cargo", "test", "--quiet"]   # argv array, never a shell string
timeout_s = 600
```

- `check`: after the agent is done, `checks/` is copied over the working tree, then `command`
  runs. Exit code 0 is a pass. Hidden checks keep the agent from reading or weakening the
  tests that judge it.
- `review`: no command can judge the result (docs, commit message, planning). The run produces
  a **review packet** (prompt, diff, rubric) and waits for a verdict (`eval grade`).
- `check+review`: both; a failed check skips the review.
- Where suites live: `.spillway/evals/` in a project (cases that look like that project's
  work), or any folder passed with `--suite`. Spillway's own repository only holds the tiny
  suite used by its integration tests.

## Interface

```bash
# Validate a suite without running anything
spillway-orchestrator eval check --suite <dir>

# Run a campaign: every selected case on every selected model
id=$(spillway-orchestrator eval run --suite <dir> --models <m1,m2,...> \
       [--type <type>] [--level N2] [--case <case-id>] [--repeat 3] \
       [--max-runs-per-model <n>] [--dry-run])

# Continue a campaign: only runs that are missing or `skipped`
spillway-orchestrator eval run --resume "$id"

# Review-graded runs
spillway-orchestrator eval pending [--campaign "$id"] [--json]
spillway-orchestrator eval packet <run-id>            # prints the packet, model name hidden
spillway-orchestrator eval grade <run-id> --verdict accepted|changes|rejected \
       --reviewer <provider/model@version>

# Results
spillway-orchestrator eval show <run-id> [--json]
spillway-orchestrator eval report [--campaign "$id"] [--type <type>] [--level N3] \
       [--since YYYY-MM-DD] [--json]
```

- `--dry-run` prints the run matrix and the number of runs per model, and runs nothing: the
  operator sees the quota cost before spending it.
- `--models` takes rotation models and candidates alike, in the `provider/model@version` format
  validated by the module shared with `log` and the agents' Git identity.
- `run` prints the campaign id on stdout and progress on stderr, one plain line per finished
  run (no cursor movement, no colour when stderr is not a terminal).
- Exit codes: `0` campaign complete, `3` campaign incomplete (skipped runs remain, resume
  later), `2` invalid input (nothing written), `1` internal error.

## Run lifecycle

1. **Prepare**: materialise the fixture in a throwaway working tree (never a project
   worktree), initialise a git repository in it so the result is a diff.
2. **Agent**: start the agent runner on that tree with the model and `prompt.md`, inside a
   container, within `agent.timeout_s`. Record duration, exit status, and tokens when the
   runner reports them.
3. **Collect**: store the diff and the runner's log as artefacts of the run.
4. **Check** (if any): in a **new** container, without network, copy `checks/`, run the
   command. Record pass or fail and the output.
5. **Review** (if any): the run goes to `pending` until `eval grade`.
6. **Clean up**: remove the tree and the containers, whatever the outcome.

Run states: `passed`, `failed`, `pending` (waits for a verdict), `skipped` (with a reason:
`quota`, `rate-limit`, `provider-unreachable`, `engine-error`, `interrupted`), `timeout`
(agent or check exceeded its limit: counts as a failure of the model).

### Agent runner

How a model is started is not hard-coded. The environment declares one runner: an argv
template with placeholders (`{model}`, `{prompt_file}`, `{workdir}`), an image, the name of
the environment variable that carries each provider's API key, and how to recognise a
quota or rate-limit refusal (exit code or output pattern). The orchestrator will need the same
definition to start real agents: it is specified once, in a shared module (see open
question 3).

### Scheduling and quotas

- Runs go through the same limits as everything else on the environment (agents in parallel,
  CPU and RAM thresholds). No dedicated lane, no per-project quota.
- Per model: `--max-runs-per-model` caps the campaign. On a quota or rate-limit refusal the
  model's remaining runs are marked `skipped: quota` at once (no retry loop) and the other
  models continue.
- Runs are interleaved across models and cases, so a campaign cut short still compares models
  on the same cases.

## Scoring and report

For each (type x level x model), over finished runs only (`skipped` excluded):

- number of runs, pass rate on checks, acceptance rate in review (`accepted` only), share of
  `changes` and `rejected`, timeouts;
- a **confidence interval** on each rate (Wilson, 95 %) and the run count next to every rate;
- median duration, median tokens when known;
- runs skipped for quota (the practical availability of the model).

Ranking per (type x level):

- models are ordered by success rate (check pass, then review acceptance);
- two models whose intervals overlap are reported as **not separated**, in the same rank;
- under a minimum number of runs (default 5 per type x level x model) the verdict is
  `insufficient-data`, never a rank.

The report ends with a **proposal** section: for each model, the tier the figures suggest per
level, next to its current tier when known, in words (`keep`, `move up`, `move down`,
`insufficient-data`). It is a text for the operator, not an action.

Human output: plain tables with text headers, verdicts in words, no meaning carried by colour
or symbols alone. `--json` everywhere there is an output.

## Storage

- `~/.local/state/spillway/eval/runs.jsonl`: append-only, one line per event (`campaign`,
  `run-start`, `run-finish`, `grade`), each with `v` (format version), same writing rules as
  the attempt journal (exclusive file lock, single `write` then `sync_data`, unreadable lines
  reported with their number and ignored).
- `~/.local/state/spillway/eval/artefacts/<run-id>/`: diff, runner log, check output. Mode
  `700`. Bounded size per file (truncated with a marker).
- Each run records the suite's content hash and the case's content hash, so results of a
  modified case are never mixed with the old ones.

## Security

- **Model output is untrusted.** The agent runs in a rootless container (through the
  container-engine abstraction; nothing Podman-specific outside its adapter) that sees only
  the throwaway tree. No home directory, no SSH agent, no GitHub token, no deploy key, no
  `/etc/spillway`.
- **API keys**: the agent container receives the key of the evaluated provider only, as an
  environment variable, never on a command line, never written to the journal, the artefacts
  or the packet. Artefacts are scanned for the key's value before being stored and the match
  is redacted.
- **Check container**: no network, no API key, CPU, RAM and time limits. `checks/` is mounted
  after the agent container is gone.
- **Case content is code that runs.** `check.command` and the runner come from files: argv
  arrays only, no shell interpolation. A suite never runs outside a container. As for project
  definitions, the first run of a suite on an environment asks for the operator's confirmation
  (the suite's content hash is remembered).
- **Data leaves the machine.** Prompts and fixtures are sent to the providers, free tiers
  included. A suite built from a project that is outside the "no data constraint" perimeter
  must not be run: `suite.toml` carries `data = "public" | "private"`, and `private` suites
  are refused unless the model's provider is listed as allowed for private data in the
  environment's configuration.
- **Self-assessment bias**: `grade` is for the reviewer or the operator, never the evaluated
  model. The packet hides the model's name (a neutral label per run) so the verdict is blind.
- **Benchmark leakage**: a public repository exposes its cases to future model training.
  Hidden `checks/` of real suites stay out of public repositories.
- No personal value in suites, examples or tests committed to this repository.

## Tests expected

- **Unit** (in each module): `case.toml` and `suite.toml` validation (every refusal), run
  matrix and interleaving, resume (which runs are missing), state machine of a run, mapping of
  runner refusals to `skipped` reasons, budget cap, Wilson interval on known values, ranking
  with overlapping intervals, `insufficient-data`, content hashes, key redaction.
- **End to end** (integration tests that start the binary): `eval check` on valid and invalid
  suites; a full campaign with a **fake runner** (a script that applies a canned diff) and a
  fake container engine: pass, fail, timeout, quota refusal then `--resume`; `pending` then
  `grade` then `report`; `--json` conforms to its schema; exit codes; nothing written on
  invalid input; concurrent campaigns on the same journal.
- One integration test with the real container engine, skipped when the engine is absent.
- `cargo clippy -- -D warnings` and `cargo fmt --check` clean.

## Out of scope for the first version

- Generating cases from a project's history (a merged pull request gives a base commit, a
  task and its tests): the most valuable source of cases, specified later.
- Evaluating the **review** type itself (cases with seeded defects, score = defects found),
  which is how reviewer models, Claude included, would be compared.
- Editing the rotation policy from the report.
- A view in the desktop application.

## Prerequisites

- The Cargo workspace and the release CI (not in the repository yet).
- The container-engine abstraction with its Podman adapter (at least: run a container with a
  mounted folder, limits, network on or off).
- The module shared with `log`: task types, levels, model identifier.

## Task breakdown (proposal)

Tiers and models follow the rotation policy in force when a task starts; review by Claude.

| # | Task | Type | Level |
| --- | --- | --- | --- |
| E1 | Case and suite format: parsing, validation, content hashes, `eval check`, tests | code + tests | N2 |
| E2 | Journal and artefacts: events, states, storage, `eval show`, tests | code + tests | N2 |
| E3 | Runner: lifecycle, agent runner definition, containers, refusals mapped to `skipped`, key handling, fake runner and fake engine for tests | code + tests | N4 (secrets, isolation) |
| E4 | Campaigns: matrix, interleaving, budget, `--dry-run`, `--resume`, exit codes, tests | code + tests | N3 |
| E5 | Review-graded runs: `pending`, `packet` (blind), `grade`, tests | code + tests | N2 |
| E6 | Report: aggregation, intervals, ranking, proposal section, table and JSON, tests | code + tests | N3 |
| E7 | User documentation (`docs/model-evaluation.md`) and a first real suite, outside this repository | docs | N2 |

E1 and E2 are independent; E3 needs both; E4 and E5 need E3; E6 needs E2.

## Open questions

1. **Which open-source models, through which access?** The policy set OpenRouter and the local
   model aside (2026-12-01). The feature is provider-agnostic, but evaluating open-source
   models needs at least one access to them.
2. **Place of the command**: `spillway-orchestrator eval`, next to `log` (itself still to be
   confirmed).
3. **Where the agent runner is declared**: environment configuration (proposed, it is a fact
   about the machine) or the orchestrator's own configuration.
4. **Who writes the first cases, and from which projects?** The figures are worth what the
   cases are worth: 5 runs per (type x level x model) is the minimum to rank.
5. **Quota share**: a fixed cap per campaign (proposed) or a daily share of each provider's
   quota reserved for evaluation.
6. **Evaluating reviewers** (Claude models and possible alternatives): later task or part of
   this one?
