# Model routing: user guide

[Français](../fr/model-routing.md)

The matrix says which models exist and at which level of difficulty each one may be used.
It is one file, `routing.toml`, written by the operator only. No Spillway command changes it.
From it and from the [attempt journal](spillway-log.md), Spillway picks the model of a task and
proposes corrections that you apply by hand.
Specification: [spec-model-routing.md](../../specs/spec-model-routing.md).

| Step | Command |
| --- | --- |
| [Write and check the matrix](#write-and-check-the-matrix) | `spillway routing check`, `show` |
| [Pick a model](#pick-a-model) | `spillway-orchestrator routing pick` |
| [Record attempts](#record-attempts) | `spillway-log start`, `finish`, `review` |
| [Read the follow-up table](#read-the-follow-up-table) | `spillway-log stats` |
| [Review the week](#weekly-review) | `spillway routing review`, `proposals` |
| [Approve a task of the highest level](#approve-a-task-of-the-highest-level) | `spillway-log approve` |

Also: [private projects](#private-projects), [security limits](#security-limits).

`spillway orchestrator configure` copies `routing.toml` to a
[remote orchestrator](orchestrator.md#a-remote-orchestrator).

Not built yet: the session wrapper that records attempts by itself. No command calls a model.

The examples use the placeholder names of the
[example matrix](../../crates/spillway-routing/examples/routing.toml) and can be run in order from
the root of the repository, with the binaries on `PATH`. They write under your home folder: to
try them without touching your own matrix and journal, first run
`export HOME=$(mktemp -d); unset XDG_CONFIG_HOME`.

## Write and check the matrix

```bash
mkdir -p ~/.config/spillway
cp -i crates/spillway-routing/examples/routing.toml ~/.config/spillway/routing.toml
spillway routing check     # valid: <path> (levels: 5, models: 7)
spillway routing show
```

Replace the placeholder names with your models, then run `check` again after every edit: a
refused file stops `show`, `pick`, `review`, `spillway-log start` and `spillway-log approve`.

### The file

**Where it is.** Default place: `$XDG_CONFIG_HOME/spillway/routing.toml`, else
`~/.config/spillway/routing.toml`; on Windows `%APPDATA%\spillway\routing.toml`.
`--file <path>` reads another one. Start from the
[example](../../crates/spillway-routing/examples/routing.toml), whose names are placeholders.

| Table | Keys |
| --- | --- |
| top | `format = 1` |
| `[parameters]` (optional) | see below |
| `[[levels]]` | `number` (from 1, no gap), `meaning` (1 to 200 characters) |
| `[[models]]` | `id`, `provider`, `access` (`free` or `subscription`), `level`, `lane` (`agent` by default, or `single`), `validation` (false by default), `private_code` (false by default) |
| `[projects.<id>]` | `default_level_5` (false by default), `private` (true by default) |
| `[agents.<role>]` | `default_level_5` |

- **Order inside a level and lane**: free models first, then subscription ones; inside each
  kind, the order of the file.
- **Validation.** The highest declared level is the one that needs the operator's approval
  (level 5 in a five-level matrix). Each of its models must carry `validation = true`, and no
  other model may.
- **`default_level_5`** lets a project or an agent role use that highest level without a
  per-task approval. `project-lead` and `review-release` have it unless the file sets it to
  `false`. The roles are `project-lead`, `lead-architect`, `dev-back`, `dev-front`,
  `qa-back`, `qa-front`, `fixer`, `review-code`, `review-pr`, `review-security`, `review-accessibility` and
  `review-release`.
- **`private_code`** says the model may receive private code. Leave it off for any provider
  that may record prompts.
- **A project is private** unless `[projects.<id>]` says `private = false`, so a project the
  file does not list is private. A private project only gets models with `private_code`.
- **Identifiers** (`id`, `provider`, project): 1 to 128 letters, digits or `. _ : / -`,
  starting with a letter or digit. A model `id` may also have `@`; a project identifier has
  no `/`.
- Write a model `id` as `provider/model@version`, the only form
  [`spillway-log`](spillway-log.md) records. `check` does not require it yet.
- Never put a provider key in this file. Unknown keys are refused.

| Parameter | Default | Accepted | Meaning |
| --- | --- | --- | --- |
| `max_failures` | 2 | 1 to 10 | failures before a task moves up one level |
| `min_success` | 0.5 | above 0, up to 1 | success floor of a level |
| `min_attempts` | 10 | 1 to 10000 | fewer attempts: not enough data |
| `swap_margin` | 0.15 | 0 to 1 | cost difference that reorders two models |
| `max_unavailable` | 0.5 | above 0, up to 1 | share of quota failures that retires a model |
| `max_wait_hours` | 24 | 1 to 720 | longest acceptable wait for a quota |

### Checking and reading it

```text
spillway routing check [--file <path>] [--json]
spillway routing show [--level <n>] [--lane agent|single] [--file <path>] [--json]
```

`check` refuses: an unknown level; level numbers with a gap or a repeat; a level with no
model in the agent lane; a model of the highest level without `validation = true`, or
another model with it; a model listed twice in a lane; a parameter out of range; an invalid
identifier; an unknown agent role, key or value; an unsupported `format`; a file over
256 KiB. A syntax or type error is reported alone, with its line; otherwise every refusal is
listed.

`show` prints one row per model, in the order of the pick, then the meaning of the levels and
who uses the highest level by default. It refuses an invalid file, like `check`.

`--file <path>` checks or shows another file, for instance a copy you are editing. `--level`
and `--lane` narrow `show`.

Exit status: `0` done, `2` invalid usage or matrix (or no file), `1` internal error.

With `--json`, a result or a refused file is one object on stdout, with `contract: 1` and
`ok`; a refused file has `problems`, each with `message` and `line` (or `null`). A usage
error is always plain text on stderr.

## Pick a model

```text
spillway-orchestrator routing pick --level <n> --lane agent|single --project <id>
       [--agent <role>] [--task <id> --repo <owner/repo> --approval <approval-id>]
       [--failures <n>] [--exclude <model>,...] [--json]
```

It prints one model identifier on stdout and the reason on stderr. It reads the matrix at the
default place only, and calls no model. With the example matrix, where the project `demo` is not
listed and is therefore [private](#private-projects):

```bash
pick="spillway-orchestrator routing pick --lane agent --project demo"
$pick --level 2                  # provider-b/example-medium@1
$pick --level 2 --failures 2     # provider-b/example-large@1, after two failures
$pick --level 2 --exclude provider-b/example-medium@1    # provider-b/example-large@1
$pick --level 1 --json           # goes up to level 2: no level 1 model takes private code
$pick --level 4 || echo "exit $?"    # exit 4: nothing left, the task waits
```

A public project gets the free model first:

```bash
spillway-orchestrator routing pick --level 2 --lane agent --project example-public-project
# provider-a/example-medium-free@1
```

The rules:

1. The level is the one of the brief (`--level`). A project or an agent role with
   `default_level_5` has every task at the highest level.
2. `--failures` is the number of failed attempts of the task so far (red tests or a refused
   review): the level goes up by one for each `max_failures` of them. Keep passing the level
   of the brief, not the level of the last attempt.
3. Inside the level and lane: the first model in the order above that is not in `--exclude`
   (out of quota, unreachable, already failed) and, for a private project, that has
   `private_code`. A name in `--exclude` that the matrix does not have is ignored.
4. Nothing left: the next level up, never a lower one.
5. The highest level is used only with a `default_level_5` or with an
   [approval](#approve-a-task-of-the-highest-level). Without one of them the pick stops under it.

A task already at the highest level has nowhere to go up: more failures leave it there, and the
reason says so. The pick can then return the model that just failed: name it in `--exclude` to
get the next one. When none is left, the pick exits `4`.

| Exit status | Meaning |
| --- | --- |
| `0` | a model was picked |
| `2` | invalid input, matrix or approval reference |
| `4` | no model available: the task waits |
| `5` | the task is at the highest level and nothing allows it: ask for approval |
| `1` | internal error |

With `--json`, stdout is one object with `contract: 1` and `ok`: `model`, `provider`,
`access`, `level`, `lane`, `picked_by` (the value for `spillway-log start --picked-by`),
`private` and `reason`; or `code` and `message` on a refusal (a usage error is plain text).

## Record attempts

One attempt is a `start`, a `finish`, then any number of `review`. All options and accepted
values are in [`spillway-log`](spillway-log.md).

```bash
id=$(spillway-log start --task T-12 --repo acme/demo --type code --level 2 \
       --model provider-b/example-medium@1 --agent dev-back --language rust \
       --lane agent --picked-by matrix --project demo)
spillway-log finish "$id" --outcome done --tests-first-pass yes --attempts 1 \
       --escalated no --tokens-in 52000 --tokens-out unknown
spillway-log review "$id" --verdict accepted --reviewer provider-a/example-small@1
spillway-log show "$id"
spillway-log chain T-12          # every attempt of the task, in order
```

- Use `--outcome quota` or `error` when the quota or the runner failed: it is not counted
  against the model's success. Then pick again with `--exclude`.
- An attempt that nobody reviews is not a success in the follow-up table.
- After a failure, pass the earlier identifier with `--escalated-from`.
- The model is recorded as you give it: `start` does not check that the matrix lists it, nor
  that it may receive private code.

## Read the follow-up table

```bash
spillway-log stats
spillway-log stats --level 2 --language rust --since 2026-01-01
spillway-log stats --json
```

One row per agent, language, level, lane and model. Read `SUCCESS` with its count and its
`95% INTERVAL`: `100% (1/1)` with `21-100%` says almost nothing. `n/a` means there is nothing
to divide by. Each figure is defined in
[the follow-up table of `spillway-log`](spillway-log.md#follow-up-table), with `--file` to
read the journals of several machines.

## Weekly review

```text
spillway routing review [--since YYYY-MM-DD] [--format table|markdown|json | --json]
       [--file <journal>]... [--matrix <path>] [--env <destination>]...
spillway routing proposals [--json]
spillway routing schedule install|remove|status
```

`review` proposes changes to the matrix from the journal. It calls no model and never writes
`routing.toml`.

- **Journals.** Without `--file`, the journal of this machine and those of the environments,
  collected over SSH (see [the weekly review](weekly-review.md), which also covers
  `schedule`). With `--file`, the files named replace the local journal. An event present twice
  counts once. A line that cannot be read is reported and left out. `--file` is a journal; the
  matrix is `--matrix`.
- **Period.** The figures cover the attempts started in the last 8 weeks, or since `--since`.
  "The week" is the last 7 days.
- **Saved reports.** Each run writes `<date>.md` and `<date>.json` (UTC date, mode 600) in
  `~/.local/state/spillway/routing-reviews`, over those of the same day. `proposals` lists
  them, latest first.

To see a proposal, record ten refused attempts of one model (the default `min_attempts`):

```bash
for i in 1 2 3 4 5 6 7 8 9 10; do
  a=$(spillway-log start --task F-$i --repo acme/demo --type code --level 3 \
        --model provider-b/example-large@1 --agent dev-back --language rust \
        --lane agent --picked-by matrix --project demo)
  spillway-log finish "$a" --outcome done --tests-first-pass no --attempts 2 \
        --escalated no --tokens-in 40000 --tokens-out 2000
  spillway-log review "$a" --verdict rejected --reviewer operator
done
spillway routing review
spillway routing proposals
```

### Read the report

The report has, in this order: `PROPOSALS` (number, proposal, level, lane, model, change),
`EVIDENCE` (reason, figures and attempt identifiers of each), `NOTES` when something is worth
knowing but no change is proposed, `NOT ENOUGH DATA`, then the follow-up table per model and
per agent and language. The example gives:

```text
NUMBER  PROPOSAL   LEVEL  LANE   MODEL                       CHANGE
1       move down  3      agent  provider-b/example-large@1  move from level 3 to level 2 (it is the only model of its level: add another one first)
```

Before applying one, look at its attempts (`spillway-log show <id>`): the journal can be
written by any process of the account. An exit status other than `0` means no report: `2` for
invalid usage, a refused or missing matrix or a `--file` that does not exist, `1` for an
internal error, such as a journal that cannot be read.

### Proposals

Each proposal carries its reason, its figures and the identifiers of the attempts behind it.
The report ends with the follow-up table per model, then per agent and language. "Attempts"
below are finished ones, without `quota` and `error`, at the level and lane of the model.

| Proposal | Made when |
| --- | --- |
| move down | at least `min_attempts`, and the upper bound of the 95 % interval of success is under `min_success` |
| move up | at least `min_attempts`; the lower bound of the interval is above the median success of the models of the level (two or more with `min_attempts`); first pass at least equal to the best model of the level above (one or more with `min_attempts`) |
| reorder | two models of the same level, lane and access, each with `min_attempts` that report tokens: the later one costs less per success than the earlier one by more than `swap_margin`, as a share of the earlier cost |
| place | a model the matrix does not have in that lane, with `min_attempts` picked by the operator at a level, and success of at least `min_success`; the lowest such level |
| retire | at least `min_attempts` started (all levels of the lane) and more than `max_unavailable` of them ended by `quota`; or at least `min_attempts` finished in the week, none `done` (`error` left aside) |
| raise load | in the week, a task ended by `quota` started again more than `max_wait_hours` later |
| not enough data | a model with fewer than `min_attempts`, listed with its count |

The review takes the cautious side:

- An attempt `done`, not escalated and never reviewed counts as a success against a move
  down, and as a failure for a move up, a placement or the cheaper side of a reorder.
- Nothing is moved into the highest level, or out of it, and nothing is placed there. A
  model under the floor at level 1 or at the highest level is reported as a note.
- A wait is seen only once the task has started again, so a task still waiting, or one the
  pick refused before any attempt, does not show.
- A model listed in the matrix without the `provider/model@version` form never matches the
  journal.

### Apply a proposal by hand

| Proposal | Edit in `routing.toml` |
| --- | --- |
| move down, move up | change `level` of the model |
| reorder | move its `[[models]]` block before the other one |
| place | add a `[[models]]` block: `id`, `provider`, `access`, `level`, `lane`, `private_code` |
| retire | delete the block of that lane |
| raise load | add a model, or another access, at that level |

Then run `spillway routing check` and `spillway routing show`, and copy the file to the other
machines that pick.

A level must keep at least one model in the agent lane. A move or a retirement that would leave
a level without one, alone or together with the others, says so in its change. In the example,
`provider-b/example-large@1` is alone at level 3, so moving it down as proposed is refused until
another model takes its place. Change its `level` to `2`, and add:

```toml
[[models]]
id = "provider-b/example-large@2"
provider = "provider-b"
access = "subscription"
level = 3
private_code = true
```

```bash
spillway routing check
```

## Approve a task of the highest level

The highest declared level (5 in the example) needs your approval, task by task, except for the
projects and agent roles with `default_level_5`. The brief writer asks; you decide. Run these
commands on the machine that picks: `pick` reads the approval in that machine's journal. The tasks
of an orchestrator are approved with [`task.approve`](orchestrator.md#approving-the-highest-level).

```bash
spillway-orchestrator routing pick --level 5 --lane agent --project demo --task T-20 \
  || echo "exit $?"    # exit 5: ask for approval
approval=$(spillway-log approve --task T-20 --repo acme/demo --level 5 --by operator \
  --reason "changes authentication")
spillway-orchestrator routing pick --level 5 --lane agent --project demo \
  --task T-20 --repo acme/demo --approval "$approval"      # provider-d/example-top@1
spillway-log start --task T-20 --repo acme/demo --type code --level 5 \
  --model provider-d/example-top@1 --agent dev-back --language rust \
  --lane agent --picked-by matrix --project demo --approval "$approval"
```

- The approval names a repository, a task and a level. It counts only for that task of that
  repository, and only if its level is the highest one.
- It serves every later attempt of the task: keep its identifier, no new approval is asked.
- An approval recorded before approvals named a repository approves nothing. It stays in the
  journal and reports; record it again with the command above (`--repo`) and use the new
  identifier.
- `start` asks for it too, when the level or the model is of the highest level.
- To refuse, approve nothing: lower the level in the brief and pick with that level. A lower
  level still reaches the highest one through failures only with an approval.

### Projects with their own agents

The managed definition of the brief writer carries this rule. A project that already has agents
of its own, or does not use Spillway yet, gets it by adding this to its agent instructions:

```markdown
- Whoever writes a task brief never chooses level 5 of the model matrix, nor asks for an
  Anthropic model, on their own. For a critical task they write why in the brief and mark it
  `awaiting-approval`. They never write the approval themselves.
```

## Private projects

A project is private unless the matrix says otherwise, and so is a project the file does not
list:

```toml
[projects.example-public-project]
private = false
```

- A private project is only given models with `private_code = true`, whatever its level. When
  none is left at a level, the pick goes up; when none is left at all, the task waits (exit `4`).
- `private_code` is your statement about a provider. Spillway cannot check what the provider
  does with prompts.
- Give a private project at least one `private_code` model in each level and lane you use, or
  its tasks will run higher than needed.
- `--project` must be the identifier of `[projects.<id>]`: a misspelt one is private.

## Security limits

The routing prevents mistakes. It does not stop a hostile process.

- **Same account, same files.** `pick` and `spillway-log` trust the matrix and the journal as
  they are on disk, found through `HOME` and `XDG_CONFIG_HOME`. An agent running under your
  account can edit the matrix, add an approval or attempts, or point those variables elsewhere.
- **Callers are not identified.** `--by` is free text, and `approve` and `review` accept any
  caller. That agents do not grade or approve themselves is a rule, not an enforcement.
- **An approval does not expire.** It serves every attempt of its task in its repository. Use
  task ids that do not repeat within a repository.
- **Only `pick` applies `private_code`.** A model launched without it, or recorded by `start`,
  is not filtered.
- **Keys and content.** No provider key goes in `routing.toml`. The journal and the reports
  hold metadata only, including repository and project names: do not put a prompt, code or a
  private address in a value.
