# The weekly review on the workstation

[Français](../fr/weekly-review.md)

`spillway routing review` makes one report of proposed changes to the model matrix from the
attempt journals of all environments. It runs on the workstation, calls no model and never
writes the matrix. The rules of the proposals are in
[the spec](../../specs/spec-model-routing.md), section "Weekly review".

## Which environments are read

The journal of the workstation is always read. The others are named in
`environments.toml`, next to `routing.toml` (`$XDG_CONFIG_HOME/spillway/` or
`~/.config/spillway/`), as SSH destinations:

```toml
environments = ["dev-server-1", "agent@dev-server-2.example.com"]
```

```bash
chmod 600 ~/.config/spillway/environments.toml
```

Machines added with [`spillway env add`](environments.md) are in the same file, as tables; their
confirmed host key is required when their journal is collected.

This file stays on the workstation. Unlike `routing.toml`, never copy it to an environment,
where agents could read it. The review refuses it when other accounts can read or write it.

`--env <destination>` adds one for a single run and can be repeated. A destination cannot be
empty, start with `-` or hold a space. A port, a user or a key is best set in `~/.ssh/config`,
with the `Host` name as destination. With `--file <journal>`, the named files replace the local
journal and `environments.toml` is not read.

## How a journal is collected

For each destination, at the same time:

```bash
ssh -a -x -T -o ClearAllForwardings=yes -o BatchMode=yes -o ConnectTimeout=15 \
    -o ForwardAgent=no -o ForwardX11=no -o PermitLocalCommand=no \
    -o ControlMaster=no -o ControlPath=none -- <destination> spillway-env rpc
```

with a [`journal.export`](spillway-env.md#attempt-journal) request on standard input. SSH asks
nothing: the host key must already be known and the key usable without a prompt. An answer is
limited to 16 MiB and 60 seconds. Every event is validated again on the workstation; an event
found in two journals counts once. The standard error output names at most 20 ignored lines per
journal and counts the others.

The events are written by agents, so treat them as claims. An environment can add attempts or
reviews that change a proposal, including reviews of attempts made elsewhere. Each proposal
lists the attempts behind it: check them before editing the matrix.

## Environments that cannot be read

The report names them with the reason (table, markdown and JSON), and `routing proposals`
repeats their names. Their attempts are missing from the figures: run the review again once
they answer. The exit status stays 0, since a report was made. In JSON, `environments` holds
one entry per destination: `destination`, `collected`, `events`, `skipped_lines`, `error`.

| Reason | What to do |
| --- | --- |
| `ssh ended with status 255` | check `ssh -o BatchMode=yes <destination> true` |
| `its spillway-env has no 'journal export'` | update Spillway on that environment |
| `no answer within 60 s`, `larger than` | check the environment and the size of its journal |

## Every week

```bash
spillway routing schedule install   # can be run again
spillway routing schedule status
spillway routing schedule remove
```

`install` writes `spillway-routing-review.service` and `.timer` in `~/.config/systemd/user/`
and enables the timer, without root. The review runs on Mondays at 09:00; a run missed because
the machine was off happens when the user session next starts. Run `install` again if the
`spillway` program moved. A unit of the same name that `spillway` did not write is left alone.

Read the result with `spillway routing proposals`, and the messages of the last runs with
`journalctl --user -u spillway-routing-review.service`.

- The service has no terminal and may not see your SSH agent. A key that needs a passphrase
  or a hardware touch then fails, and the environment is reported as not collected.
- Without systemd (macOS, Windows, a container), `install` and `status` say so and write
  nothing: run `spillway routing review` from the system's scheduler.
- User timers only run while the user has a session, unless lingering is enabled
  (`loginctl enable-linger`).
