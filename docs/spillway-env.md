# `spillway-env` (Rust): command line and RPC

One binary per environment, run under the agent account, never as root. It never asks a
question. Results go to stdout, messages to stderr.

Implemented today: `version`, `environment info`, `environment check`, `environment stats`.
The other commands of the contract answer `unknown_command`. Until they exist, workspaces are
managed by the Bash tool of [scripts/vps-dev-setup/](../scripts/vps-dev-setup/README.md).

## Command line

```bash
spillway-env version
spillway-env environment info [--json] [--actor <actor>]
```

The output is plain text; `--json` prints the result line described below. `<actor>` is
`operator`, `orchestrator` or `provider/model@version`; without the option it is
`$SPILLWAY_MODEL`, else `unknown`. It is declared, not verified.

## RPC form

`spillway-env rpc` reads one JSON request on stdin (64 KiB at most), up to its end. Over SSH
the remote command line is a constant, so nothing needs quoting:

```bash
echo '{"contract":1,"command":"environment.info","actor":"operator","args":{}}' \
  | ssh dev-server-1 spillway-env rpc
```

| Field | | |
|---|---|---|
| `contract` | required | integer, the contract of the caller |
| `command` | required | `<group>.<verb>`, or `version` |
| `actor` | optional | as above; `unknown` when absent |
| `args` | optional | object; an argument the command does not know is refused |

The last line of stdout is the result:

```json
{"ok":true,"contract":1,"data":{}}
{"ok":false,"contract":1,"error":{"code":"not_configured","message":"...","details":{}}}
```

| Exit status | Meaning |
|---|---|
| 0 | success |
| 1 | failure, described by `error` |
| 2 | invalid request or usage |
| 3 | incompatible contract (`details.contract_min`, `details.contract_max`) |

255 is left to SSH: treat it, a time-out, or a last line that is not a result as
"environment unreachable".

`spillway-env version` needs no configuration and prints one line whose four fields never
change (`name`, `version`, `contract_min`, `contract_max`), with or without `--json`. Call it
first.

## Settings

`KEY=VALUE` lines, read as data and never executed. A remote environment has
`/etc/spillway/environment.conf` (root, 644); it wins whenever it exists. Otherwise the
environment is local and reads `~/.config/spillway/environment.conf`. The caller's variables
do not replace them.

| Key | Default | Used for |
|---|---|---|
| `SPILLWAY_ENV_NAME` | none, required | name of the environment |
| `SPILLWAY_DEV_DOMAIN` | required if remote; local is `localhost` | workspace URLs |
| `SPILLWAY_OPERATOR` | none | Git identity |
| `SPILLWAY_MAX_WORKSPACES`, `..._CEILING` | 4, 4 | workspace limit |
| `SPILLWAY_MAX_RUNS`, `..._CEILING` | 1, 4 | parallel runs (`runner` role) |
| `SPILLWAY_AUTO_UPDATE` | `patch` | `off`, `patch` or `minor` |
| `SPILLWAY_ROLES` | not declared | `dev`, `runner`, `orchestrator`, `sensei`, comma-separated |
| `SPILLWAY_RUNNER` | none | runner a `dev` environment offloads its runs to |
| `SPILLWAY_ROOT` | `~/spillway` | folder of the projects |
| `SPILLWAY_EDGE_NETWORK` | `edge` | network shared with the proxy |

The names used before the `SPILLWAY_` prefix (`ENV_NAME`, `MAX_WORKSPACES`...) are still read,
with a warning on stderr; the new name wins.

`SPILLWAY_ROLES` and `SPILLWAY_RUNNER` are not written by any tool yet. While no role is
declared, `environment info` answers `roles: null` and `environment check` runs the `proxy`
and `isolation` checks.
