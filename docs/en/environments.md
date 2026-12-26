# Environments and workspaces from the workstation

[Français](../fr/environments.md)

`spillway env` and `spillway workspace` send the same commands to every environment: a direct
call of `spillway-env` for `local` (this workstation, always listed), SSH for the others. The
commands of the environment are those of [its contract](spillway-env.md).

## Adding a machine

```bash
spillway env add dev-server-1 agent@dev-server-1
```

The [desktop application](desktop.md) does the same from its "Ajouter un environnement" screen.

The name is unique (lowercase letters, digits, `-`). The address is `user@server`, or `server`
alone when `~/.ssh/config` gives the user; `server` can be a `Host` of that file. Before you
confirm, the user, server and port that `ssh` will really use are shown. Reach the machine over your private network (Tailscale), with a key: no password is ever asked, and SSH
must not need a prompt. A port or a key file is set in `~/.ssh/config` for the server name.

The command connects, shows the fingerprint of the machine's host key and adds it once you
confirm. Compare it with what `ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub` prints on the
machine. Without a terminal, give it with `--fingerprint SHA256:...`. That key is then required
at every connection; if the machine is reinstalled, `env rm` then `env add` again.

The connection test happens before the confirmation: your key authenticates to the machine,
and nothing but `spillway-env version` is run.

When the machine cannot be added, the message says which of these it is:

| What happened | What to do |
| --- | --- |
| No machine has this name | check the address, or the `Host` in `~/.ssh/config` |
| The machine does not answer | check that it is on, and on the same private network |
| It refuses the SSH key | check the user, and that your public key is authorised for it |
| `spillway-env` is not installed for this account | [install it](install.md) on the machine |
| It has the `spillway-env` from before the binaries | [migrate the machine](../../scripts/vps-dev-setup/README.md#updating-the-tooling-root-on-the-vps), move that file away, then [install](install.md) |
| It answers something else | look at what `spillway-env version` prints there |

## Commands

```bash
spillway env ls                      # state, version, roles, use and last contact
spillway env info dev-server-1       # roles and limits
spillway env versions                # what each one runs, and the newest release
spillway env set-limit local --max-workspaces 6
spillway env set-roles dev-server-1 dev,runner
spillway env rm dev-server-1         # nothing is erased on the machine
spillway workspace ls                # every environment; --env for one
spillway workspace up acme/demo fix/login --env dev-server-1
spillway workspace down demo-fix-login --env dev-server-1
```

`--json` prints JSON on stdout. Messages go to stderr. Exit status: 0 done, 1 failure,
2 invalid usage, 3 incompatible contract, 4 environment unreachable.

The version of an environment is asked before any action. It is blocked when the contract
ranges do not meet; a different version alone blocks nothing. Limits and roles are requests:
the environment decides, and answers with its reason when it refuses. A version of
`spillway-env` that does not implement one says so. On a remote environment, `request accepted`
means the request is filed: the root service applies or refuses it afterwards, and `env info`
shows the result. `local` takes `set-limit` only, from 1 to 16 workspaces; `set-roles local` is
refused. A workstation that has `/etc/spillway/environment.conf` counts as a remote environment
for its own `spillway-env`: the 1 to 16 range does not apply, root's ceilings do.

`env versions` lists `spillway`, and `spillway-env` and `spillway-orchestrator` where they run,
next to the newest stable release. It reads the public list of releases of GitHub, without any
account, and changes nothing.

| State | Meaning |
| --- | --- |
| `up-to-date` | the newest stable release, or a newer build |
| `update-available` | a newer stable release is published; nothing is blocked |
| `incompatible` | the contract ranges do not meet: every action is blocked |
| `unknown` | the program did not answer, or no release could be compared |

`spillway-project` is not listed: each project pins its own version. GitHub or an environment that
cannot be reached is said on stderr, and the command still exits 0. To update, see
[Installing and updating](install.md#update).

The client has no command to choose a runner or to ask for an update: use
[`spillway-env environment request-runner|request-update`](spillway-env.md#requests-and-the-update-service)
on the environment.

When the client is run with `$SPILLWAY_MODEL` set (an agent), requests declare that model, and
`env add`, `env rm`, `env set-*` and `--force` are refused. This guards against mistakes, not
against an agent that unsets the variable.

## When a machine cannot be reached

The connection is given up after 10 s. The environment is shown `stale` with what was last read
and when; `ls` still exits 0. An `up` or `down` that loses its connection goes on on the
environment: read the outcome with `spillway workspace ls`.

## Files on the workstation

| File | Content |
| --- | --- |
| `~/.config/spillway/environments.toml` | the list, mode 600, shared with the [weekly review](weekly-review.md) |
| `~/.config/spillway/known_hosts.d/<name>` | the confirmed host key |
| `~/.local/state/spillway/client/<name>.json` | the last state read |

`spillway env` rewrites the list: comments added by hand are not kept. A destination written by
hand as a text (`"dev-server-2"`) is still read by the weekly review, but the other commands do
not act on it until `env add` has confirmed its key.
