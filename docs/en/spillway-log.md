# `spillway-log`: the attempt journal

[Français](../fr/spillway-log.md)

`spillway-log` records each attempt of an agent at a task: which model, at which level, how it
ended and what the reviews said. The figures that correct the model matrix are computed from it
(see [the routing spec](../../specs/spec-model-routing.md)); `spillway routing review` proposes them
([weekly review](model-routing.md#weekly-review)). Every machine writes its own journal.

It records metadata only. Never put a prompt, code, a key or a private address in a value.

## One attempt

```bash
id=$(spillway-log start --task T-12 --repo acme/demo --type code --level 2 \
       --model provider/model@version --agent dev-back --language rust \
       --lane agent --picked-by matrix --project demo)

spillway-log finish "$id" --outcome done --tests-first-pass yes --attempts 1 \
       --escalated no --tokens-in 52000 --tokens-out unknown

spillway-log review "$id" --verdict accepted --reviewer provider/other-model@version
spillway-log show "$id"
```

Run the commands as follows, so that an agent does not grade itself:

- `start` and `finish`: the session wrapper; until it exists, the operator, or from the test
  output.
- `review` and `approve`: the reviewer or the operator, never the agent that did the task.

The program cannot tell who calls it: this is a rule, not an enforcement.

## Commands

| Command | Effect | Prints |
| --- | --- | --- |
| `start` | a new attempt | its identifier |
| `finish <attempt-id>` | the result of the run, once | nothing |
| `review <attempt-id>` | one review round; all are kept, the last verdict counts | nothing |
| `approve --task <id> --repo <owner/repo> --level <n> --by <who> [--reason <text>]` | the operator's validation | the approval identifier |
| `show <attempt-id>` | one attempt, with its duration and reviews | the attempt |
| `chain <task-id>` | the attempts of one task, in the order they started | the attempts |
| `stats` | the follow-up table (below) | one row per cell |

`--json` works with every command. `spillway-log --help` lists the options.

## Follow-up table

```bash
spillway-log stats [--agent <a>] [--language <l>] [--level <n>] [--model <m>] \
       [--type <t>] [--since YYYY-MM-DD] [--file <journal>]... [--json]
```

One row per (agent, language, level, lane, model). `--since` keeps the attempts started that day
(UTC) or later. Figures are over finished attempts, without those ended by `quota` or `error`:

| Figure | Definition |
| --- | --- |
| attempts | finished attempts |
| success | last review is `accepted` and no escalation; with its Wilson 95 % interval. An attempt without a review is not a success, and is counted as `unreviewed` |
| first pass | tests green first time, and no review with `changes` or `rejected` |
| back-and-forths | mean of the `changes` and `rejected` reviews plus the retries (`--attempts` minus 1) |
| escalations | attempts finished with `--escalated yes` |
| median tokens | median of input + output; an attempt with either `unknown` is left out and counted |
| tokens per success | tokens of the attempts that report them, divided by the successes among those |
| unavailability | attempts ended by `quota` / all attempts started, unfinished ones included |

A figure with nothing to divide by is `n/a` (`null` in JSON). `--json` prints
`{"cells": [...]}`, rates from 0 to 1, with the counts `started`, `unfinished`, `quota` and
`errors`.

### Journals of several machines

Without `--file`, the local journal is read. With `--file`, only the files named are read: name
the local one too if it must count. An event present in several files counts once, so the same
journal can be given twice, or an old and a new copy of it. Attempts are told apart by their
identifier; a second, different start or finish of one is reported and left out.

The workstation collects the journals of the other environments itself during the
[weekly review](weekly-review.md).

## Values

| Option | Accepted |
| --- | --- |
| `--task` | 1 to 100 letters, digits, `.` `_` `#` `-`; starts with a letter or a digit |
| `--repo` | `owner/repo`, nested groups allowed |
| `--type` | `planning`, `code`, `tests`, `refactor`, `docs`, `commit-message`, `debug`, `deploy`, `env-setup`, `misc` |
| `--level` | 1 to 99; with a matrix file, a level it declares |
| `--project` | optional; the project as `[projects.<id>]` names it |
| `--model` | `provider/model@version` |
| `--agent` | `project-lead`, `lead-architect`, `dev-back`, `dev-front`, `qa-back`, `qa-front`, `fixer`, `review-code`, `review-pr`, `review-security`, `review-accessibility`, `review-release` |
| `--language` | a lower-case identifier; `none` when the task has no language |
| `--lane` | `agent`, `single` |
| `--picked-by` | `matrix`, `escalation`, `fallback-up`, `operator` |
| `--escalated-from` | an earlier attempt of the same task and repository |
| `--approval` | an approval of the same task and repository, at this level or above |
| `--outcome` | `done`, `gave-up`, `quota`, `error` |
| `--attempts` | number of tries in the session, up to 10000 |
| `--tokens-in`, `--tokens-out` | a number, or `unknown` when the runner does not report it (never 0 for that) |
| `--reviewer` | `provider/model@version`, or `operator` |
| `--by`, `--reason` | one line of printable characters (64 and 500 at most), without an obvious secret |

`approve` refuses a `--by` or `--reason` that holds a private key header, a known token prefix, a
URL with a password, or a long random string, and records nothing; the message never repeats the
value. Full 40 or 64 character hashes and UUIDs are accepted. This is a safety net: a short
password, or a key of exactly 40 hexadecimal characters, goes through.

## With a matrix file

When [`routing.toml`](model-routing.md) exists at its default place, `start` and `approve`
refuse a level it does not declare. `start` also needs `--approval` when the level, or the
model, is of the highest level, unless the project (`--project`) or the agent role has it by
default; that approval must be for the highest level. A matrix file that is refused by
`spillway routing check` makes both commands exit `2`.

An approval is of one task of one repository and serves every attempt of that task. Approval
lines without `repo`, written by earlier versions, are still read and exported, but `start`
refuses them and says which `approve` command replaces them. The format version stays `1`:
`repo` is an added field, which earlier versions ignore.

Without a file, any level from 1 to 99 is accepted and `--approval` is optional. Reading the
journal never depends on the matrix.

## Exit codes

| Code | Meaning |
| --- | --- |
| `0` | done |
| `2` | invalid input or unknown identifier; nothing was written |
| `1` | internal error (the journal cannot be read or written) |

Error messages never repeat the value that was refused.

`spillway-env` keeps its [calls](spillway-env.md#call-journal) in another file, `calls.jsonl`,
written through the same library. `spillway-log` does not read it.

## The journal file

`~/.local/state/spillway/attempts.jsonl`, mode `600`: one JSON object per line and per event,
with the format version `v`.

- Append-only. A correction is a new event; nothing is rewritten.
- Writes take an exclusive file lock, so parallel agents are safe.
- A line that cannot be read (cut write, edit by hand) is reported on standard error with its
  number, kept in the file and left out of the results.
- Identifiers are a UTC time and 6 random characters: they sort by time, and journals of several
  machines can be merged.

Any process of the same account can write the file. It is a measuring tool, not a proof.
