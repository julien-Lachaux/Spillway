# The call journal of `spillway-env`

Operator decision of 2026-12-23. How it is used and what each line holds:
[docs/en/spillway-env.md](../docs/en/spillway-env.md#call-journal).

## Decided

- A journal of `spillway-env` calls, **separate** from the attempt journal (`attempts.jsonl`).
- `~/.local/state/spillway/calls.jsonl`, mode 600, written through the `spillway-log` library.
- Calls made as root go to `/var/lib/spillway/calls.jsonl`: root never writes into the home folder
  of the agents' account.
- One line per call, written when it ends: `v`, `at`, `actor`, `command`, `target`, `args`
  (allow-listed), `code`, `duration_ms`. No secret may reach `args`.
- `session_mismatch` refusals are journalled.
- Rotation at 10 MiB, one archive kept. Symlinks are refused.
- No collection over SSH and no contract command.

## Choices of the implementation

- Recorded: the calls of class M, D and O, and `setup`, `install`, `self-update` (when it had
  something to do) and `metrics.install`. Reads are not.
- A journal that cannot be written warns on stderr; the command's result does not change.
- A value that is not a short plain name or path is replaced; the URL of a repository, e-mail
  addresses, the operator's name and image references are never recorded.

## Security

The agents' account owns its journal and can rewrite it: it is a record to understand mistakes,
not evidence against a hostile agent ([spec-hostile-agent.md](spec-hostile-agent.md)).

## Out of scope

Reading, showing or collecting the journal.
