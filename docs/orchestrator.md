# spillway-orchestrator

Distributes the work between the agents of the projects. Specification:
[spec-orchestrator.md](../specs/spec-orchestrator.md). Choosing a model is described in
[model-routing.md](model-routing.md).

**Only the first step is built:** tasks can be created and read. Nothing starts them yet.

## Commands

| Command | What it does |
| --- | --- |
| `serve` | Runs until stopped. The only process that writes the state. Refuses to run as root. |
| `rpc` | Reads one JSON request on stdin, writes one JSON result line. |
| `version` | Name, version and contracts, as one line of JSON. |
| `routing pick` | Chooses the model of a task. |

`serve` is not installed as a user service yet: start it yourself.

## Requests

The envelope, `contract` and exit statuses are those of `spillway-env rpc`:

```bash
echo '{"contract":1,"command":"status","actor":"operator"}' | spillway-orchestrator rpc
```

| Command | Arguments | Needs `serve` |
| --- | --- | --- |
| `version`, `status` | none | No |
| `task.list` | `project?`, `state?` | No |
| `task.show`, `task.log` | `task` | No |
| `project.assign` (operator) | `project`, `environments[]` | Yes |
| `task.create` | `project`, `title`, `type`, `instructions`, `level`, `agent`, `language?`, `environment?`, `card?` (`id`, `title`, `list`) | Yes |

`task.create` needs the matrix (`routing.toml`) of this machine, to check the level. `type` and
`agent` take the values of the journal. Whether the agent is active in the project is not checked
yet.

## State

`spillway/orchestrator/` under `$XDG_STATE_HOME` or `~/.local/state`: folders in mode 700, files
in mode 600, one JSON file per task. Instructions may hold private code: the folder stays on the
machine.
