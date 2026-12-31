# Spec: the sandbox mode of agents

Date: 2026-12-26. Status: **decided by the operator the same day, to be built now** (see
[Decisions](#decisions)).
Area: `spillway-env`. Follows [`spec-hostile-agent.md`](spec-hostile-agent.md) ("The sandbox mode").

## Why a third mode

| | `standard` | `sandbox` (this document) | `container` |
| --- | --- | --- | --- |
| What the agent runs on | the environment | the environment's own programs, read-only | an image of the project |
| What the project prepares | nothing | nothing, or a list of folders | an image, pinned by digest, that holds its whole toolchain |
| Start | immediate | about 20 ms | a few seconds |
| Keeps a hostile agent in its worktree | no | meant to; claimed only once the escape suite passes | the same |

The sandbox is for a project that wants the protection without maintaining an image. What it gives up:
**the agent sees the programs installed on the environment**, with their versions and their flaws, and
two projects cannot have two versions of a system tool.

## Goal

The same promises as the container mode, checked by the same escape suite:

- only the worktree is writable, and its `.git` file is not;
- no other file of the account is visible: clones, keys, state, start-up files, other worktrees;
- no key but the provider's; no engine socket, no user bus, no SSH agent;
- HTTPS to the operator's list of domain names only, through the same gateway program;
- no process survives the session, and none of the environment is visible;
- CPU, memory and process limits of its own;
- its work is committed outside, by the code that already does it for containers.

**Not covered**: a flaw in the kernel, which the agent talks to directly, as in a rootless container.

## Which tool confines

| | Tool | For | Against |
| --- | --- | --- | --- |
| A | **bubblewrap** (`bwrap`) | builds a view of the file system from nothing: what is not named does not exist. Own network, processes and users. Small, packaged by the common distributions, needs no root | needs unprivileged user namespaces: Ubuntu restricts them since 23.10; 26.04 ships an AppArmor profile that allows `bwrap`, and on 24.04 the operator adds one once |
| B | Landlock, from `spillway-env` itself | nothing to install, no user namespace | forbids rather than hides: `stat`, `chmod`, `chown` and others are not covered; Unix sockets need ABI 9 and UDP ABI 10, that is a very recent kernel; no process limit nor view of its own |
| C | The provider's own sandbox | already there for some providers | differs by provider and covers part of the agent only. Claude Code's documentation says its own "isn't a security boundary": it covers shell commands, not the file tools or hooks, and a command can be run again outside |
| D | Anthropic's `sandbox-runtime` | does A with a domain filter; also macOS | research preview whose configuration may change; brings Node.js to every environment |

**Decided: A**, behind a small trait as the container engine is (`Sandbox`: check, start, wait, stop),
so that another tool can be added and nothing specific to `bwrap` leaves its adapter. B can later be added
*inside* A, as a second lock, where the kernel allows it. C is never what Spillway relies on; an agent may
keep its own sandbox on top when it works nested.

Tried by hand on 2026-12-26 (bubblewrap 0.9.0, unprivileged account): the worktree is writable; writing
the `.git` file, renaming it, writing `/usr`, mounting and creating a user namespace all fail; `/home` and
`/run` do not exist; a Unix socket mounted in the sandbox reaches a program outside while the sandbox has
no network. Not tried: SELinux, and an environment with the AppArmor restriction.

## Design

**What the sandbox contains**, and nothing else:

| Path | Content |
| --- | --- |
| `/workspace` | the worktree, writable; its `.git` file read-only over it |
| `/usr` (and its links `/bin`, `/lib`…) | the environment's, read-only |
| a few files of `/etc` | those programs need, named one by one: certificates, `ld.so.cache`, a `passwd` with one user. Never the whole folder: it holds Spillway's settings and the provider's keys |
| `/agent`, brief, instructions, key | as in a container, same provider settings |
| folders the operator lists | read-only toolchains outside `/usr`, see [Toolchains](#toolchains-outside-usr) |
| the gateway's socket, `spillway-env` | the way out, see Network; both read-only |
| `/tmp`, the home folder | in memory |
| `/proc`, `/dev` | the sandbox's own, minimal |

**Launch options that are never left out**: new user, process, network, IPC, UTS and cgroup namespaces;
no further user namespace (`--disable-userns`, so bubblewrap 0.8 or later); every capability dropped; a new
terminal session; a cleared environment; the end of the parent ends the sandbox (asked again by the first program inside: the kernel forgets it when
AppArmor changes the profile, as on Ubuntu 26.04); a filter of system
calls that refuses what no build needs and other sessions could suffer from: kernel keyrings (the
session's is inherited, whatever the namespaces), `bpf`, `perf_event_open`, `userfaultfd`, `io_uring`,
and the 32-bit calls the filter cannot read. A namespace that cannot be created is an error, never a sandbox
without it: `--unshare-user`, not its `-try` form.

**Network.** The sandbox has none. The gateway (`spillway-env egress`) runs outside, itself in a sandbox
with a network and without files, and listens on a Unix socket mounted in the agent's. A forwarder
(`spillway-env`, read-only) listens on the sandbox's loopback for programs that only know `HTTPS_PROXY`.
The gateway has the environment's network, so its refusal of private addresses matters more than in a
container; its tests already cover it.

**Limits.** `bwrap` sets none. The session runs in a transient scope of the account's service manager
(`systemd-run --user --scope` with `MemoryMax`, `MemorySwapMax=0`, `CPUQuota`, `TasksMax`), with the values of
the container mode. Ending the scope ends every process. Where scopes are not available, the mode is
refused.

Values the service manager cannot apply are ignored without an error, so `spillway-env` reads them back
from the scope before the first agent.

**Secrets in arguments.** The arguments of `bwrap` are visible to the account: the key is mounted from a
file and exported by the wrapper, as in a container.

**Definition.** `agents.isolation = "sandbox"`, beside `standard` (named `shared` until 2026-12-26) and
`container`. `agents.image` is ignored with a warning from `spillway-project check`.

**Provider.** The section `[providers.<name>.container]` of `providers.toml` serves both isolated modes: the
program at `/agent`, its argv, its key. An agent sees the same paths in both.

**Never a fallback.** `agent.start` answers `not_configured` with what is missing: `bwrap`, user namespaces,
scopes, the provider's settings. `environment check` tries an empty sandbox, so the operator learns it
before the first agent.

## Toolchains outside `/usr`

The operator lists them in `sandbox.toml`, beside `egress.toml` (root's on a remote environment):

```toml
folders = ["/opt/node-22", "/home/agent-account/.rustup"]
path = ["/opt/node-22/bin"]                                  # before the system's, in PATH
env = { RUSTUP_HOME = "/home/agent-account/.rustup" }
```

- Each folder is at the same path in every sandbox of the environment, read-only. Links are followed
  first: what counts is what is mounted.
- Refused: a folder that holds more than a program (`/`, `/etc`, `/opt`, a home folder, `~/.local/share`…),
  Spillway's own, the projects', the keys'. The same check as for the provider's program.
- `path` is inside a listed folder. `env` cannot set the variables that Spillway sets.
- A folder that is missing is an error that names it, never an agent without its tools.
- A project cannot add a folder. It may later say which ones it needs, so that the refusal comes before
  the agent starts; not built now.

## What `workspace.up` becomes

`workspace.up` is a free command that runs on the environment, on files the agent wrote: for a sandboxed
agent, it is the way out. **Decided: refused, as the container mode does**, for now. The application is
described as declared containers (`spec-hostile-agent.md`, step 3). A project without an application works
at once. Running that command in the sandbox was left aside: it cannot start containers there, and the
proxy cannot reach a plain process without more work.

## Platforms

Linux only. WSL 2 is not tried yet: a Windows program started from the sandbox would run outside it, so the
documentation asks to turn `[interop]` off there until a trial shows that it is refused. On another system, `sandbox` is refused: a mode with the same name and weaker
promises would mislead. macOS would need another adapter, on a tool its vendor marks as deprecated.

## Tests expected

- Unit: the arguments built for each session (every option above, no path outside the list), the refusal
  of wide folders, each missing prerequisite.
- End to end, through the built binary, on a real `bwrap`, with and without SELinux and AppArmor.
- The escape suite of the container mode, same attempts, plus: `/proc` of other processes, abstract Unix
  sockets, `ptrace`, the user bus, `TIOCSTI` on the terminal, a process that outlives the session.

## Security notes

- The agent keeps the account's user id outside. What protects the rest is that it cannot name it: every
  path added to the sandbox is a hole to justify.
- **One agent in standard mode on the environment cancels the protection**, as for containers.
- `/usr` is readable: nothing secret may be there.
- The AppArmor profile that allows user namespaces is given to `bwrap` alone, never by turning the
  restriction off for the whole system. Any program of the account can then still use `bwrap`.
- Output of the sandbox is untrusted, as everywhere.

No interface is added here. Messages of the CLI say in words what is missing, without relying on colour.

## Work

1. The trait, the `bwrap` adapter, the operator's list.
2. The gateway on a Unix socket and the forwarder.
3. `agent.start` in this mode, sharing the wrapper, the reports and the commit with the container mode.
4. `environment check`, and the escape suite; only then may the documentation claim the protection.

## Decisions

Operator, 2026-12-26:

1. Built now, with bubblewrap. Each user of Spillway on Ubuntu 24.04 runs one command as root.
2. Toolchains outside `/usr`: a read-only list kept by the operator on each environment.
3. `workspace.up` is refused in this mode for now.
4. The default mode is renamed `standard` in the project definition; existing projects are migrated.

## Sources

- [bubblewrap](https://github.com/containers/bubblewrap)
- [Landlock, kernel documentation](https://docs.kernel.org/userspace-api/landlock.html)
- [Claude Code, Bash sandboxing](https://code.claude.com/docs/en/sandboxing)
- [Anthropic sandbox runtime](https://github.com/anthropic-experimental/sandbox-runtime)
