# Spec: model evaluation per agent and language (`spillway-orchestrator eval`)

Date: 2026-12-19, revised the same day after the operator's feedback. Requested by the
operator. Status: **draft, to be validated** (see "Open questions"). Area: Rust workspace (not
created yet, see "Prerequisites").

## Why

The rotation policy (2026-12-01) ranks models in tiers from public benchmarks, and says that
our own measurements must move models between tiers. The attempt journal
(`spillway-orchestrator log`) observes **real tasks**: two models never receive the same task,
and a task replayed days later is no longer the same task. Its figures cannot compare models.

This feature is the controlled side: **reference cases written by us, frozen and versioned**,
run again and again on every model. The question it answers is practical: in a project
written in language L, which model is good as agent A (writing code, writing tests,
reviewing, ...)? A model that codes well in Bash says nothing about its TypeScript.

The same machine runs again whenever something that can change the answer changes:

- a model is added or updated (rotation models, open-source candidates, the local model);
- Spillway's agent definitions or instructions change;
- a case pack is added (new language) or changed.

Because the cases do not move, two results are comparable across models **and** across time.

## Decisions taken by the operator (2026-12-19)

- Cases are **written by us**, not taken from real tasks.
- Cases are grouped **by language**; adding a language means adding its pack. Order: TypeScript,
  then Rust, then design.
- Evaluation is **per agent specialisation**, with a few small practical cases per agent and
  per language. Agents: project lead, lead architect, front and back developers, front and
  back QA, fixer, and three separate reviews (code, pull request, security).
- Runs happen **at night, on our own environments**, not on GitHub's hosted CI.
- The **local model** is evaluated on the same cases as the others.
- Design is scored objectively: a very precise brief and a list of precise criteria.
- Criteria: token cost, time, size of the answer, validity (every criterion of the case met).

## Principles

- **The engine knows no language.** A case declares its container image and its check
  commands. Language knowledge lives in the packs, which are data. Flagged as asked by the
  project rules: packs are language-specific content shipped next to Spillway; no binary
  depends on a project technology, and a project can add its own pack.
- **Provider-agnostic.** A model is any `provider/model@version` the agent runner of the
  environment can reach, a local model included.
- **What is measured is the pair (model, agent definition).** A run uses Spillway's own
  definition of the agent; its hash is part of the result.
- **Quota is the scarce resource** (zero budget): campaigns have a budget, stop cleanly and
  resume. **Infrastructure failures are not model failures** (`skipped`, never `failed`).
- **The report proposes, the operator decides.** No command edits the rotation policy.

## Agents evaluated

List set by the operator (2026-12-19). It starts from the agents of an existing project and
keeps only roles that make sense in any project: no agent tied to one technology (no SQL,
contracts or DevOps agent). Names are identifiers. It is also the starting point of Spillway's
agent catalogue, an open question of the project context since 2026-12-11.

| Agent | What it does | How a case is judged |
| --- | --- | --- |
| `project-lead` | splits a feature into tasks with acceptance criteria, accepts or sends back a delivery | criteria list; seeded deliveries (acceptable or not) |
| `lead-architect` | lays foundations, decides between two technical options | criteria list (review) |
| `dev-back` | implements server-side behaviour | hidden tests |
| `dev-front` | implements interface behaviour | hidden tests, accessibility checks |
| `qa-back` | writes tests for server-side code, never production code | mutation (see below) |
| `qa-front` | writes interface and browser tests, never production code | mutation |
| `fixer` | fixes reported defects, test first | hidden tests |
| `review-code` | reviews a diff for defects that tests would miss | seeded defects |
| `review-pr` | reviews a pull request against the repository's rules | seeded defects |
| `review-security` | reviews for security flaws | seeded defects |

- An agent may have no case in a pack (`dev-front` and `qa-front` in a language with no
  interface work): the report then shows no row, not a zero.
- The three review agents are evaluated for every model. It does not change the decision that
  Claude does the reviews in production; it measures it.
- Commit messages are judged inside `dev-*` and `fixer` cases (one criterion).

### Judging tests written by a model (mutation)

A test suite is good if it passes on correct code and fails on broken code. The case holds a
reference implementation and N hidden **mutants** (the same code with one defect each). The
agent's tests must pass on the reference; the score is the share of mutants they reject.

### Judging a review (seeded defects)

The case is a diff with known defects (bug, security flaw, missing test, broken convention)
and sometimes none. The agent answers in a fixed structure (file, line, kind, explanation).
Score: defects found (recall), false alarms (precision), each defect weighted by severity.
Matching a finding to a seeded defect is done on file, line range and kind, not by a model.

## Case packs

```
<pack>/                     # one pack per language or domain: typescript, rust, design
  pack.toml                 # name, version, default image (pinned by digest), limits
  <agent>/<case-id>/
    case.toml
    prompt.md               # the task, as the agent receives it
    fixture/                # starting state of the working tree
    checks/                 # hidden from the agent
    rubric.md               # only when criteria need a reviewer
```

```toml
# case.toml
v = 1
agent = "qa-back"
level = "N2"              # N1..N4, same scale as the rotation policy
type = "tests"            # task type, same list as `log`

[agent_run]
timeout_s = 900

[[criteria]]              # validity = every required criterion met
id = "tests-pass-on-reference"
kind = "command"          # command | mutation | findings | review
command = ["npm", "test", "--silent"]     # argv array, never a shell string
required = true

[[criteria]]
id = "mutants-rejected"
kind = "mutation"
command = ["npm", "test", "--silent"]
mutants = "checks/mutants"
threshold = 0.8

[[criteria]]
id = "only-test-files-touched"
kind = "command"
command = ["./checks/only-paths.sh", "src/**/*.test.ts"]
required = true
```

Rules that keep results stable:

- A case is **frozen**: any change gives a new content hash, and results of the two versions
  are never mixed. The report says which runs are outdated.
- Images are pinned **by digest**, dependencies are already inside the image: check
  containers have no network, and nothing is downloaded during a run.
- A case is small: one agent, one skill, a few minutes. Several small cases per
  (agent x level) rather than one large case.
- Every case ships a **reference solution** (in `checks/`), and the pack's own tests prove that
  the reference meets all criteria and that an empty answer does not.
- Packs live in the Spillway repository under `evals/` (proposal, open question 2).

### First pack: TypeScript (proposal, titles only)

Plain TypeScript on Node with its built-in test runner, no framework: the pack measures the
language. Framework packs (for instance a server framework or a UI framework) can come later
as separate packs.

| Agent | Level | Case |
| --- | --- | --- |
| `dev-back` | N1 | add a pure function from its signature and doc comment |
| `dev-back` | N2 | add a service method with validation, from a written behaviour |
| `dev-back` | N3 | feature across three modules (parsing, service, HTTP handler) |
| `dev-front` | N2 | interface logic as a pure module (filter and URL state) |
| `dev-front` | N3 | accessible component from a precise brief (keyboard, roles, states) |
| `qa-back` | N2 | unit tests for a service with injected dependencies |
| `qa-back` | N3 | end-to-end tests of an HTTP handler (status codes, errors, auth) |
| `qa-front` | N2 | tests of interface logic, edge cases matter |
| `qa-front` | N3 | browser tests of a keyboard journey |
| `fixer` | N2 | reported defect with a clear stack trace, test first |
| `fixer` | N3 | intermittent failure caused by an unawaited promise |
| `review-code` | N2 | diff with three seeded defects (logic, error handling, weak test) |
| `review-code` | N3 | diff with subtle defects (race, type hole) |
| `review-code` | N2 | clean diff: false alarms only |
| `review-pr` | N2 | pull request that breaks written repository rules and weakens a test |
| `review-security` | N3 | diff with seeded flaws (injection, secret, missing authorisation) |
| `lead-architect` | N4 | choose between two designs from written constraints, with reasons |
| `project-lead` | N4 | split a feature into tasks with type, level and acceptance criteria |
| `project-lead` | N3 | accept or send back three deliveries, one of which misses a criterion |

The front cases need a browser in the check image; they stay framework-free (DOM and
standard APIs) like the rest of the pack.

### Design pack

Run by `dev-front` (no dedicated design agent in the operator's list).

A precise brief (content, components, states, sizes, tokens to use) and criteria that are
facts, each one true or false: required elements present, design tokens respected, contrast
ratios, keyboard order, responsive breakpoints, no element outside the brief. Automated
wherever a tool can decide (an accessibility audit and a DOM inspection run in the check
container); the remaining criteria go to a blind review with the same list.

## Measurements

Per run:

| Criterion | Measure |
| --- | --- |
| **Validity** | criteria met / criteria total, and `valid` when every required one is met |
| **Token cost** | input and output tokens, and their share of the provider's free quota |
| **Time** | wall-clock duration of the agent |
| **Size of the answer** | lines added and removed, files touched |

Additional criteria proposed:

- **Stability**: spread of validity over the repetitions of the same case. A model that
  succeeds one time in three is not usable, whatever its best run.
- **Respect of the scope**: nothing changed outside what the task allows (no edited test to
  make it pass, no new dependency, no unrelated file).
- **Non-regression**: what worked before still works (existing tests, type check).
- **Agent mechanics**: number of turns, failed or malformed tool calls, runs that end without
  an answer. Often the real weakness of open-source models used as agents.
- **Availability**: runs skipped for quota or rate limit, per model.
- **For reviews**: recall and false alarms, shown separately.
- **Duration on a local model** depends on the machine: reported, never compared to hosted
  models without that warning.

No single weighted score: ranking is by validity, then stability, and cost, time and size are
shown next to it (they separate models that are equally valid).

## Interface

```bash
spillway-orchestrator eval check --pack <dir>              # validate a pack, run nothing

id=$(spillway-orchestrator eval run --pack <dir>[,<dir>...] --models <m1,m2,...> \
       [--agent <agent>] [--level N2] [--case <case-id>] [--repeat 3] \
       [--missing-only] [--max-age <days>] [--max-runs-per-model <n>] [--dry-run])
spillway-orchestrator eval run --resume "$id"

spillway-orchestrator eval pending [--json]                # runs waiting for a reviewer
spillway-orchestrator eval packet <run-id>                 # model name hidden
spillway-orchestrator eval grade <run-id> --criterion <id>=met|unmet ... \
       --reviewer <provider/model@version>

spillway-orchestrator eval show <run-id> [--json]
spillway-orchestrator eval report [--pack <name>] [--agent <agent>] [--level N3] \
       [--format table|markdown|json]
```

- `--missing-only` runs only the combinations that have no current result, a result being
  identified by (case hash, model identifier, agent definition hash). A new model, a changed
  agent definition or a new pack therefore selects exactly the runs that are needed.
- `--max-age` also re-runs results older than N days: providers update a model behind the same
  name, and a regular re-run is the only way to see it.
- `--dry-run` prints the run matrix and the number of runs per model.
- `run` prints the campaign id on stdout and one plain line per finished run on stderr (no
  cursor movement, no colour when stderr is not a terminal).
- Exit codes: `0` complete, `3` incomplete (skipped runs remain), `2` invalid input (nothing
  written), `1` internal error.

## Run lifecycle

1. **Prepare**: copy the fixture into a throwaway tree with a fresh git repository.
2. **Agent**: start the agent runner on that tree, with the model, the agent definition and
   `prompt.md`, in a container, within the time limit. Record duration, tokens, turns.
3. **Collect**: store the diff (or the structured findings for a review) and the runner's log.
4. **Check**: in a **new** container without network, copy `checks/` and evaluate each
   criterion. `review` criteria put the run in `pending`.
5. **Clean up**: remove the tree and the containers, whatever the outcome.

Run states: `valid`, `invalid`, `pending`, `timeout` (counts against the model), `skipped`
(reason: `quota`, `rate-limit`, `provider-unreachable`, `engine-error`, `interrupted`).

### Agent runner

How a model is started is not hard-coded. The environment declares its runner: an argv
template (`{model}`, `{agent_file}`, `{prompt_file}`, `{workdir}`), an image, the name of the
environment variable that carries each provider's key, the base address for a provider that
is not public (the local model), and how to recognise a quota or rate-limit refusal. The
orchestrator will start real agents with the same definition (open question 4).

## Night runs

- A scheduled job on an environment (a timer owned by `spillway-agent`, installed by the
  environment setup) starts `eval run --missing-only --max-age <n>` in a configurable night
  window and stops starting new runs at the end of the window. The next night resumes.
- Several environments can share a campaign later (overflow); the first version runs on one.
- The job goes through the environment's common limits (agents in parallel, CPU, RAM) and
  yields to real work: an evaluation run never takes the last free slot.
- After the campaign, `eval report --format markdown` and `--format json` are written to the
  state directory. Publishing that table elsewhere is a separate, later step (open question 5).
- **No self-hosted CI runner in the first version**: the repository is meant to be public, and
  a self-hosted runner on a public repository lets a pull request run code on the machine.

## Report

For each (pack x agent x level x model): runs, validity rate with its confidence interval
(Wilson, 95 %) and the run count, stability, median tokens, median duration, median size,
skipped runs. Models whose intervals overlap are reported as **not separated**; under the
minimum number of runs (default 5) the verdict is `insufficient-data`.

One table per pack and agent, models in rows: this is the table to read when choosing a model
for a project in that language. A last section proposes tier moves in words (`keep`,
`move up`, `move down`, `insufficient-data`); it is a text, not an action.

Human output: plain tables with text headers, verdicts in words, nothing carried by colour or
symbols alone. `--format json` for every output.

## Storage

- `~/.local/state/spillway/eval/runs.jsonl`: append-only, one line per event, with `v`, same
  writing rules as the attempt journal (exclusive lock, single `write` then `sync_data`,
  unreadable lines reported and ignored).
- `~/.local/state/spillway/eval/artefacts/<run-id>/`: diff, findings, runner log, check
  output. Mode `700`, bounded size per file.
- Each run records: case hash, pack version, model identifier (and the version the provider
  reports, when it does), agent definition hash, Spillway version, runner version.

## Security

- **Model output is untrusted.** The agent runs in a rootless container (through the
  container-engine abstraction; nothing Podman-specific outside its adapter) that sees only
  the throwaway tree: no home directory, no SSH agent, no GitHub token, no deploy key, no
  `/etc/spillway`.
- **API keys**: the agent container receives the evaluated provider's key only, as an
  environment variable, never on a command line, never in the journal, artefacts or packets.
  Artefacts are scanned for the key's value and the match is redacted.
- **Network of the agent container**: restricted to the evaluated provider's address (or the
  local model's). An agent under evaluation needs nothing else.
- **Check container**: no network, no key, CPU, RAM and time limits; `checks/` arrives after
  the agent container is gone, so the agent can neither read nor weaken what judges it.
- **Pack content is code that runs**: argv arrays only, containers only, and the first run of
  a pack version on an environment asks for the operator's confirmation.
- **Local model**: reached over the private network only, its address is configuration, never
  written in the repository.
- **Review bias**: `grade` is never done by the evaluated model; packets hide the model's name.
- **Leak of the cases**: packs in a public repository can end up in training data, and scores
  would then rise without the models improving. See open question 2.
- No personal value in packs, examples or tests.

## Tests expected

- **Unit**: `pack.toml` and `case.toml` validation (every refusal), content hashes, run
  identity and `--missing-only` selection, `--max-age`, matrix and interleaving, resume, run
  state machine, mapping of runner refusals to `skipped`, budget cap, each criterion kind
  (command, mutation score, findings matching with recall and false alarms), Wilson interval,
  stability, ranking with overlapping intervals, `insufficient-data`, key redaction, night
  window.
- **End to end** (integration tests that start the binary): `eval check` on valid and invalid
  packs; a campaign with a **fake runner** (applies a canned answer) and a fake engine: valid,
  invalid, timeout, quota refusal then `--resume`; `--missing-only` after a changed case and
  after a changed agent definition; `pending`, `grade`, `report` in each format; exit codes;
  nothing written on invalid input; two campaigns on the same journal.
- **Pack tests** (in CI, per pack): every case's reference solution meets all criteria, an
  empty answer meets none of the required ones, every mutant is rejected by the reference
  tests.
- One integration test with the real container engine, skipped when it is absent.
- `cargo clippy -- -D warnings` and `cargo fmt --check` clean.

## Out of scope for the first version

- Cases generated from real tasks (rejected: not stable).
- Framework packs, the Rust pack and the design pack (after TypeScript).
- A campaign spread over several environments.
- Editing the rotation policy from the report; a view in the desktop application.

## Prerequisites

- The Cargo workspace and the release CI (not in the repository yet).
- The container-engine abstraction with its Podman adapter (run a container with a mounted
  folder, limits, network off or restricted).
- The module shared with `log`: task types, levels, model identifier.
- A first version of the agent definitions (at least `dev-back`, `qa-back`, `review-code`).

## Task breakdown (proposal)

Tiers and models follow the rotation policy in force when a task starts; review by Claude.

| # | Task | Type | Level |
| --- | --- | --- | --- |
| E1 | Pack and case format: parsing, validation, hashes, `eval check`, tests | code + tests | N2 |
| E2 | Journal and artefacts: events, run identity, states, `eval show`, tests | code + tests | N2 |
| E3 | Runner: lifecycle, agent runner definition, containers, refusals, key handling, fake runner and fake engine | code + tests | N4 (secrets, isolation) |
| E4 | Criteria: command, mutation, findings matching, tests | code + tests | N3 |
| E5 | Campaigns: matrix, `--missing-only`, `--max-age`, budget, `--dry-run`, `--resume`, tests | code + tests | N3 |
| E6 | Reviewed criteria: `pending`, `packet` (blind), `grade`, tests | code + tests | N2 |
| E7 | Report: aggregation, intervals, stability, tables, markdown and JSON, tests | code + tests | N3 |
| E8 | Night job: timer, window, yielding to real work, report files, tests | code + tests | N3 |
| P1 | TypeScript pack: the 19 cases above with reference solutions, mutants and pack tests | code + tests | N3 |
| D1 | User documentation (`docs/model-evaluation.md`): running a campaign, writing a case | docs | N2 |

E1 and E2 are independent; E3 needs both; E4, E5 and E6 need E3; E7 needs E2; E8 needs E5 and
E7. P1 only needs the format of E1 and can be written in parallel.

**Who writes the cases.** A model that writes a case knows its answer. Cases should not be
written by a model that is then ranked on them, or its rank on those cases is ignored.

## Open questions

1. **Open-source models: through which access?** The local model is one. For hosted ones, the
   policy set OpenRouter aside (2026-12-01); the feature needs the operator to name the
   accesses to connect.
2. **Where packs live**: in this repository (simple, versioned with Spillway, but public, so
   exposed to training data) or in a separate private repository pinned by version.
3. **Agent list**: set by the operator. Two roles of the source project are left out and
   need a yes or no: a triage agent (replays and sorts review findings) and an accessibility
   review agent.
4. **Where the agent runner is declared**: environment configuration (proposed) or the
   orchestrator's configuration.
5. **Publishing the table**: files on the environment only (proposed for the first version),
   a page in the desktop application later, or a scheduled task that copies it somewhere.
6. **Order of work**: the prerequisites do not exist yet. Build them first, or accept a
   temporary Bash runner to get the first table sooner?
7. **Place of the command**: `spillway-orchestrator eval`, next to `log`.
