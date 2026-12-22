# Spec: the brief commands of `spillway-project`

Date: 2026-12-22. Area: crate `crates/spillway-project/`, scope `project`. Related:
[`spec-project-definition.md`](spec-project-definition.md) (the definition, its schema, its
validation) and [`spec-spillway-project.md`](spec-spillway-project.md) (the binary, its launcher
and its output rules). Neither is changed here.

## Why

A new project needs a definition, `.spillway/project.toml`. Decisions this spec implements:

- **2026-12-11, guided project creation.** Spillway generates the brief prompt from the JSON
  Schema; nobody maintains it by hand. A person gives it, with their own starting prompt, to the
  model of their choice, outside Spillway. Spillway validates the JSON that comes back and
  produces a correction message to send back as is. The person completes the `"to-be-decided"`
  fields and the `open_questions`. The starting prompt is kept in `.spillway/`.
- **2026-12-21.** The definition is TOML. The brief step accepts the model's JSON and
  `spillway-project` writes it out as TOML.

Spillway never calls a model: both commands are offline and only exchange text with a person.

## The loop

```bash
# 1. Keep the starting prompt, and get the brief prompt.
spillway-project brief-prompt --starting-prompt idea.md > brief.md
# 2. Give brief.md and idea.md to a model; save its answer in answer.json.
# 3. Validate the answer. Exit 1: send correction.md back to the model, and start again from 2.
spillway-project validate --for-llm answer.json > correction.md
# 4. Exit 0: .spillway/project.toml is written. Settle the points listed, then:
spillway-project check
```

## Commands

Both follow the common rules of `spec-spillway-project.md`: `--json`, `--quiet`,
`--project-dir <path>`, never interactive, nothing staged or committed. Like `check`, they need a
project with a lock (`lock_missing` otherwise) and run at the pinned version, so the prompt, the
validation and the later `check` use the same schema. A missing pinned version is
`version_not_installed`; it is never downloaded.

`<file>` is a path relative to the current folder, or `-` for standard input.

### `brief-prompt [--starting-prompt <file>] [--force]`

Prints the brief prompt on stdout, and nothing else there.

With `--starting-prompt`, it first keeps that text, byte for byte, in
**`.spillway/starting-prompt.md`**:

- It must be UTF-8 text, not blank, at most 64 KiB (`starting_prompt_invalid`).
- If a different starting prompt is already kept, the command refuses (`starting_prompt_exists`)
  unless `--force` is given. The same content is a success that writes nothing.
- Lines that look like a secret give a `secret_suspected` warning (see "Security").
- It is a file of the project, reviewed and committed like the definition, never a managed file:
  a lock that lists it is invalid.

The starting prompt is **not** repeated in the output: the person gives both texts to the model.
So the output depends on the Spillway version only, and a secret in the starting prompt is not
copied to a terminal or a log.

### `validate [--for-llm] [--force] <file>`

Reads the model's JSON answer, validates it at the **draft** level (undecided facts and open
questions are accepted) and, when it is valid, writes `.spillway/project.toml`.

| Case | stdout | stderr |
| --- | --- | --- |
| Not valid | nothing | one line per problem, then a summary |
| Not valid, `--for-llm` | the correction message, nothing else | a summary |
| Valid | the success line | what is left to settle |
| Valid, `--for-llm` | nothing | the success line, what is left to settle |

With `--for-llm`, stdout is therefore either empty or a message to paste.

**What is left to settle** is what `check` would say about the file just written: undecided
fields, open questions, a declared script that does not exist yet, a value that looks like a
secret, a leftover `.spillway/project.json`. These lines start with `to complete:` or `warning:`
and do not change the exit status: the answer is a valid draft, and the rest is for a person.

## Generating the prompt

A pure function from the schema to Markdown text: same schema, same bytes. Only the instructions
that are not about a field (what to do, how to answer) are written in the code. Parts, in order:

1. The task, the form of the answer (one JSON object, no text around it), and the `description` of
   the schema itself, which carries the rules on facts, `"to-be-decided"` and secrets.
2. **Fields**, in the order of the schema. For each one: its JSON pointer (`<key>` for a free
   name, `<n>` for an item of a list), whether it is required (or required only when its parent is
   present), the accepted values in words, the names accepted by a map, its `description` and its
   `examples`.
3. **Named values**: each entry of `$defs` that has a `description` (`argv`, `tbd`...) is described
   once, and fields refer to it by name. Entries without a description are expanded in place.
4. **Rules between fields**: the `description` of each `if`/`then` rule of the top-level `allOf`.
5. **Smallest valid answer**, built from the required fields and their first example.

Every constraint the validator applies is in the prompt. A test fails when the schema uses a
keyword the generator does not know, so a new kind of rule cannot be left out silently.

## Reading the answer

- At most 64 KiB (`definition_too_large`) and 32 levels (`definition_too_deep`), both checked
  before parsing.
- Tolerated, because models do it and it is unambiguous: a UTF-8 byte order mark, blank space
  around the object, one Markdown code fence around the whole answer. Any other text around the
  object is `definition_parse_error`.
- The same key twice in one object is an error, as in TOML: keeping one silently would hide the
  other.
- `300.0` is the integer `300`, as in JSON Schema.
- A wrong or missing `schema_version` is a mistake of the model, corrected like any other field: it
  never suggests upgrading Spillway or the project, and exits with 1.

## The correction message

`definition::render_for_model` (the same problems, pointers and hints as `check`), followed by one
fixed line asking for the whole corrected object. Example:

```
Your JSON is not valid. Fix only these fields:
- /languages: schema_violation: must be a list of strings or "to-be-decided", found an integer (rule: anyOf)
  hint: Programming languages used in the repository, most important first; e.g. ["TypeScript"]

Reply with the whole corrected JSON object, and nothing else.
```

It never repeats a rejected value, lists at most 200 problems and says how many it leaves out.

## Writing the TOML

- **Deterministic**: fields in the order of the schema, free names (`agents`, `conventions`,
  `runs.env`) in alphabetical order, whatever the order in the answer. Plain values come before
  tables, as TOML requires.
- One `[table]` per object, `[[open_questions]]` per question, lists on one line, strings between
  double quotes. Control characters, and the invisible or text-direction characters that could hide
  something in a review, are written as escapes.
- The text is validated again as TOML before it is written (it can pass 64 KiB when the JSON did
  not).
- An existing `.spillway/project.toml` with other content is never replaced without `--force`
  (`definition_exists`): it may hold comments and decisions of a person. A new file has no comment
  to lose. The same content is a success that writes nothing.
- A new file is created only if the path is still free. With `--force`, a temporary file in the
  same folder is renamed over the old one, so an interruption never leaves half a definition.
- Neither command writes through a symbolic link, nor over something that is not a regular file.

## Exit status

| Exit | Meaning | Codes |
| --- | --- | --- |
| 0 | Prompt printed; or answer valid and definition in place. Warnings allowed. | |
| 1 | The answer, or a file of the project, must change. | `definition_invalid`, `definition_exists`, `starting_prompt_invalid`, `starting_prompt_exists`, `lock_missing`, `lock_invalid` |
| 2 | Usage error, including an input file that does not exist. | `invalid_usage` |
| 3 | The lock is newer than this binary can read. | `lock_format_unsupported` |
| 4 | The machine is at fault. | `io_error`, `version_not_installed`, `binary_checksum_mismatch` |

`definition_invalid` is the code of the result; each problem inside keeps its own code
(`schema_violation`, `definition_parse_error`...).

## `--json`

One object on stdout, same envelope as `check`, with or without `--for-llm`:

- `brief-prompt`: `data` has `version`, `prompt`, `starting_prompt` (the path when the option was
  given, else `null`) and `warnings`.
- `validate`, valid: `data` has `version`, `path`, `written` (`false` when the content was already
  there), `to_complete` and `warnings`.
- `validate`, not valid: `error.code` is `definition_invalid`; `error.details` has `version`,
  `problems` and `correction` (the message for the model).

## Security

- **Model output is untrusted.** It is bounded before parsing, parsed as data, validated by the
  strict schema, and never executed, expanded or passed to a shell. Declared programs are looked up
  as files, never started. Writing the definition approves nothing: the first run of each command
  still waits for a person (definition spec).
- **Secrets in the starting prompt.** Each word and each `NAME=value` goes through the heuristics of
  the definition library. The warning gives the line number and nothing of the value, and says to
  remove it from the kept file and from the text given to the model. It is a safety net: the
  command does not refuse, and a prompt without a warning is not proven clean.
- Input is read from a file or stdin, never from an argument, which would stay in the shell history.
- No network, no credential read, no path taken from the answer is written to.

## Accessibility

The rules of `spec-spillway-project.md` apply: every line of a report starts with a word, no ANSI
sequence, no symbol alone carries a meaning, one problem per line with its place first. The prompt
and the correction are plain Markdown with headings and lists, no table, readable line by line with
a screen reader.

## Tests

Unit:

- A fixed schema gives the prompt kept in a fixture file. On the real schema: every description,
  example and enum value is in the prompt, every keyword is known, the smallest answer is valid.
- An invalid answer gives exactly the expected correction.
- JSON to TOML and back gives the same tree, for the full example, for free names and for hostile
  strings; the library accepts the result; the order of the answer does not matter.
- Reading: fence, byte order mark, duplicate key, integral number, text around, size, depth.
- Secrets in free text: each kind is found, ordinary prose is not.

End-to-end, on the built binary, for both commands: each exit status above that belongs to them,
stdout and stderr of each case, no ANSI sequence, `--json`; overwriting with and without `--force`;
symbolic links; hostile answers (huge, deep, wrong types, declared commands and shell syntax that
would create a marker file); a secret in the starting prompt never shown.

## Open questions

- **Q1. Names** of the commands and options, to confirm: `brief-prompt` and `validate --for-llm`
  are proposals. `validate` also writes the definition, which its name does not say; an alternative
  is `brief prompt` and `brief import`.
- **Q2. Name of the kept prompt**: `.spillway/starting-prompt.md`, to confirm. It is committed by
  default, so it is public in a public repository.
- **Q3. Brief prompt as a managed file.** `spec-spillway-project.md` lists it among the managed
  files and leaves the choice open (its Q3). It is generated on demand here, which needs no copy;
  proposed answer: remove it from the managed set.
- **Q4. Wording of the schema.** Two descriptions end up in the prompt with text that means nothing
  to a model: "DRAFT (see specs/...)" and "(specs/spec-container-engine.md, section 5)". To reword
  in the schema.
- **Q5. Before `init`.** A lock is required, so the brief comes after `init`. If the interface must
  brief before adopting Spillway, the rule on projects without a lock has to change.

## Out of scope

- Calling a model, and the guided creation interface.
- Editing the definition field by field: a person edits the TOML file.
- `init`, `sync` and `upgrade`.
