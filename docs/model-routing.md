# Model routing: the matrix

The matrix says which models exist and at which level of difficulty each one may be used.
It is one file, `routing.toml`, written by the operator only. No Spillway command changes it.
Specification: [spec-model-routing.md](../specs/spec-model-routing.md).

Available today: `spillway routing show` and `spillway routing check`. Picking a model
(`spillway-orchestrator routing pick`), the journal and the weekly review are not built yet.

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
| `[projects.<id>]` | `default_level_5` |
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

## Commands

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
