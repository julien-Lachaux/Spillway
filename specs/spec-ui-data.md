# Data core of the desktop interface

The data layer of the future desktop application, as a pure Rust library
(`crates/spillway-ui-data`). No Tauri, no Node, no SSH: the application's Rust core calls it.

## Decisions it follows

Operator's decisions of 2026-12-22 ("interface data and history") and section 15 of the
`spillway-env` contract:

- No central API. The Rust core queries the environments with `spillway-env` over SSH; the Vue
  view touches neither SSH nor the database.
- Each environment keeps its own CPU and memory records and gives them on demand between two
  instants. The workstation fetches them only to draw a chart or a report, and caches them **in
  memory**.
- SQLite on the workstation **only** for what must survive a restart: the last known state and the
  read notifications. A copy of the runs and of the journal for search is only "possible": not
  built here.
- `environment.history`: `from`, `to`, `step?` (60 s at least), at most 2000 points per answer; a
  gap stays a gap.
- Notifications are computed by the client (2026-12-19): no contract change.

Everything below this line is an implementation choice, open to change.

## Database

- SQLite through `rusqlite`, with SQLite compiled in (`bundled`): no system library needed.
- File: `$XDG_STATE_HOME/spillway/client/ui.sqlite` (default `~/.local/state/...`), next to the
  other files the client keeps. Mode 600, folder 700 when created here. A symbolic link, a
  non-file or a file open to other accounts is refused.
- Migrations: numbered SQL steps, `PRAGMA user_version`, applied in one transaction at opening.
  A database of a newer version, or of another application, is refused and left untouched. A
  damaged database is reported, never deleted by the library.

### Tables

- `last_state(environment, kind, observed_at, body)`: one row per environment and kind (`info`,
  `stats`, `workspaces`, `repositories`, `checks`), replaced at each save. `body` is the JSON of
  the contract type, 1 MiB at most. A body that no longer decodes (the types changed) counts as
  absent.
- `read_notification(id, read_at)`: the identifiers the caller marked as read. The caller defines
  them (opaque text, 200 bytes at most); they must be stable from one computation to the next.

### Purge

Run by the caller, never on its own:

- the state of environments that are no longer in the client's list (`local` is always kept);
- the read marks older than 90 days whose notification the caller no longer computes. A mark whose
  notification still exists is kept at any age, so it does not come back as unread.

## Curves (memory only)

A cache per environment and step:

- Steps are whole minutes. The environment counts its steps from `from`, so the cache asks for
  ranges aligned on multiples of the step: answers then merge without shifting.
- The cache says which ranges are missing, each short enough for 2000 points.
- The last 2 minutes are never considered complete (the collector writes a minute once it is over),
  so they are asked again.
- An answer is checked before it is kept: same step as asked, at most 2000 points, finite values,
  readable times. Points outside the range or off the grid are dropped.
- A gap stays a gap. Past 200 000 points in memory, the least recently used series go first (the one in use
  stays).
- Nothing is written to disk.

## Not here

SSH transport, the queries themselves, the computation of notifications, alert thresholds (client
configuration), the Tauri commands and the view.
