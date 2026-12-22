# Model routing: the matrix

The matrix says which models exist and at which level of difficulty each one may be used.
It is one file, `routing.toml`, written by the operator only. No Spillway command changes it.
Specification: [spec-model-routing.md](../specs/spec-model-routing.md).

Available today: `spillway routing show`, `check`, `review` and `proposals`,
`spillway-orchestrator routing pick` and the journal ([`spillway-log`](spillway-log.md)).
Collecting the journals of the environments and the weekly timer are not built yet.

## The file

Default place: `$XDG_CONFIG_HOME/spillway/routing.toml`, else
`~/.config/spillway/routing.toml`; on Windows `%APPDATA%\spillway\routing.toml`.
`--file <path>` reads another one. Start from the
[example](../crates/spillway-routing/examples/routing.toml), whose names are placeholders.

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
  `qa-back`, `qa-front`, `fixer`, `review-code`, `review-pr`, `review-security` and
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

## Picking a model

```bash
spillway-orchestrator routing pick --level <n> --lane agent|single --project <id> \
       [--agent <role>] [--task <id> --approval <approval-id>] [--failures <n>] \
       [--exclude <model>,...] [--json]
```

It prints one model identifier on stdout and the reason on stderr. It reads the matrix at the
default place only, and calls no model.

1. The level is the one of the brief (`--level`). A project or an agent role with
   `default_level_5` has every task at the highest level.
2. `--failures` is the number of failed attempts of the task so far (red tests or a refused
   review): the level goes up by one for each `max_failures` of them. Keep passing the level
   of the brief, not the level of the last attempt.
3. Inside the level and lane: the first model in the order above that is not in `--exclude`
   (out of quota, unreachable, already failed) and, for a private project, that has
   `private_code`.
4. Nothing left: the next level up, never a lower one.
5. The highest level is used only with a `default_level_5`, or with `--approval`: an approval
   of `--task`, at that level, recorded in this machine's journal by `spillway-log approve`.
   Without one of them the pick stops under it.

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

The pick trusts the matrix and the journal as they are on disk, found through `HOME` and
`XDG_CONFIG_HOME`. An agent that runs under the same account can change them, so this stops
a mistake, not a hostile process.

## Weekly review

```bash
spillway routing review [--since YYYY-MM-DD] [--format table|markdown|json | --json] \
       [--file <journal>]... [--matrix <path>]
spillway routing proposals [--json]
```

`review` proposes changes to the matrix from the journal. It calls no model and never writes
`routing.toml`: you apply a proposal by editing the file, then run `check`.

- **Journals.** Without `--file`, the journal of this machine. With `--file`, only the files
  named: copy the journal of each machine here, give them all, and you get one report. An
  event present in two files counts once. `--file` is a journal; the matrix is `--matrix`.
- **Period.** The figures cover the attempts started in the last 8 weeks, or since `--since`.
  "The week" is the last 7 days.
- **Saved reports.** Each run writes `<date>.md` and `<date>.json` (UTC date, mode 600) in
  `~/.local/state/spillway/routing-reviews`, over those of the same day. `proposals` lists
  them, latest first.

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

Exit status: `0` done, `2` invalid usage, matrix or journal file, `1` internal error.

## Reading the matrix

```bash
spillway routing check [--file <path>] [--json]
spillway routing show [--level <n>] [--lane agent|single] [--file <path>] [--json]
```

`check` refuses: an unknown level; level numbers with a gap or a repeat; a level with no
model in the agent lane; a model of the highest level without `validation = true`, or
another model with it; a model listed twice in a lane; a parameter out of range; an invalid
identifier; an unknown agent role, key or value; an unsupported `format`; a file over
256 KiB. A syntax or type error is reported alone, with its line; otherwise every refusal is
listed.

`show` prints one row per model, then the meaning of the levels and who uses the highest
level by default. It refuses an invalid file, like `check`.

Exit status: `0` done, `2` invalid usage or matrix (or no file), `1` internal error.

With `--json`, a result or a refused file is one object on stdout, with `contract: 1` and
`ok`; a refused file has `problems`, each with `message` and `line` (or `null`). A usage
error is always plain text on stderr.
