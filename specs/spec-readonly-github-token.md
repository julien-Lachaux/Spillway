# Spec: read-only GitHub token for agents

Date: 2026-12-18. Requested by the operator. Area: `scripts/vps-dev-setup/` (scope `vps`).

## Context

- The operator created **one** fine-grained GitHub token, shared by the agents of a few
  repositories (Spillway among them).
- Token permissions, all **read-only**: Contents, Pull requests, Actions, Commit statuses
  (Metadata is automatic). No write permission, no account permission. Expiry: about 90 days.
- On the operator's workstation the token lives **outside any repository**, in
  `~/.config/agents-github/readonly.token` (mode 600, folder mode 700).
- Goal: an agent can read GitHub (`gh pr view`, `gh run view`, `git fetch` over HTTPS) but
  **GitHub itself** refuses any write (`git push`, `gh pr merge`, labels, comments). Only the
  operator's main session writes to GitHub, with the operator's own credentials.
- Reference implementation (a project's herdr tab configuration): the agent tab starts
  `/bin/sh -c` with fixed code that reads the file, stops if the read fails or the token is
  empty, exports `GH_TOKEN`, then runs `exec env -u SSH_AUTH_SOCK <agent command>`:
  ```sh
  GH_TOKEN=$(cat "$HOME/.config/agents-github/readonly.token") && [ -n "$GH_TOKEN" ] || exit 1; export GH_TOKEN; exec env -u SSH_AUTH_SOCK PATH=<...> claude --agent <role> ...
  ```
  `GH_TOKEN` takes precedence over the credentials stored by `gh`. Dropping `SSH_AUTH_SOCK`
  removes the SSH agent, so no push over SSH with the keys it holds.

## Tasks

1. **Inventory.** List every place where Spillway starts an agent (herdr tabs on the
   workstation, `spillway-agent` sessions on the VPS, skills such as `spillway-env`, scripts
   under `scripts/vps-dev-setup/agent/`). For each one, note which GitHub credentials the agent
   gets today (stored `gh` login, SSH key, deploy key, `GH_TOKEN`).
2. **Workstation.** Every agent launch on the workstation reads the token from the file above
   with the pattern above. The path is configurable (one variable, default as above), never
   hard-coded in several places. The token value never appears in a command line, a log, the
   repo or a process list.
3. **Fail closed.** If the file is missing, unreadable or empty, the agent does **not** start
   (exit code ≠ 0, clear message). It must never fall back to the operator's stored credentials.
4. **VPS (`spillway-agent`).** Check that the agent account only holds a read-only token. If it
   uses another credential, document it and propose (do not apply) the switch, in this spec's
   report.
5. **Docs.** Describe the setup in `docs/` (where the token lives, how to rotate it at expiry,
   how to check it). No token value anywhere.
6. **Tests.** bats tests for the launch logic: file absent → exit ≠ 0 and command not run;
   file empty → same; file present → `GH_TOKEN` exported and `SSH_AUTH_SOCK` unset for the
   child command (fake token, fake command).

## Acceptance criteria (each one shown with the command and its output)

- **Token is read-only**, from an agent session:
  `gh api -X POST repos/<owner>/Spillway/labels -f name=test-jeton-ro --silent` →
  `Resource not accessible by personal access token (HTTP 403)`. If it succeeds, delete the
  `test-jeton-ro` label and stop: the token is wrong. Do **not** use
  `gh api repos/<repo> --jq .permissions` as proof: it gives the operator's role, not the
  token's rights.
- **Reads work**: `gh auth status` shows the fine-grained token (from `GH_TOKEN`),
  `gh pr list -R <owner>/Spillway` succeeds.
- **No push**: `git push --dry-run` over HTTPS is refused by GitHub (403); `ssh-add -l` fails
  in the agent session.
- **Fail closed**: launching with the file renamed gives a non-zero exit and no agent session.
- bats tests green; shellcheck clean.
- Report (≤ 30 lines): what changed, inventory, VPS status, commands and outputs.

## Out of scope

Creating or rotating the token (the operator does it). Changing its permissions or repository
list.

## Report (2026-12-18)

**Changed.** `scripts/vps-dev-setup/client/spillway-agent-run.sh` (installed as
`spillway-agent-run`): the single workstation launcher. Path in one variable,
`SPILLWAY_AGENT_TOKEN_FILE`. Fails closed (exit 78) on a missing, non-regular, unreadable, empty,
group/other-readable or non-fine-grained (`github_pat_`) token file. Child gets `GH_TOKEN`; loses
`SSH_AUTH_SOCK`, `GITHUB_TOKEN`, `GH_ENTERPRISE_TOKEN`, `GITHUB_ENTERPRISE_TOKEN`; every Git
credential helper is reset for the command and github.com answers with the token, so HTTPS Git
never reaches a stored operator credential (covered by a test). 19 bats tests in
`tests/agent-run.bats`; shellcheck clean. Doc: `docs/en/agents-github-readonly.md`.

**Inventory.**

| Launch point | GitHub credentials today |
|---|---|
| herdr tabs (workstation, defined in each project, not in Spillway) | `GH_TOKEN` read-only, no SSH agent; but Git HTTPS helpers and on-disk SSH keys were not neutralised. Switch to `spillway-agent-run` |
| `spillway-agent` sessions on the VPS (SSH, VS Code Remote) | No token, no `gh` (decision 2026-12-07). **One deploy key per repo, with write access** (`repo-add` asks for it and checks it with a dry-run push) |
| `skills/spillway-workspace` | Starts no agent; uses the repo's deploy key through `git` |
| `agent/*.sh`, `verify/*.sh` | Setup and checks; start no agent, no GitHub credential |

**VPS status.** Not checked on the machine (no access from this session); from the code, no
GitHub token exists there. The agent account can push through write deploy keys, which goes
against "only the operator writes". **Proposal (not applied):** add deploy keys **without**
"Allow write access" (`repo-add --read-only`, with the write check replaced by a check that the
push is refused), and push agent branches from the operator's session. The operator decides, as it
changes the VPS workflow (agents push their branches today). Check commands are in the doc.

**Decided since.** Only the operator workstation pushes (2026-12-21), and deploy keys on `dev`
environments become read-only **later** (2026-12-23): until that is built, they keep their write
access, which nothing must use to push.

**Acceptance commands** run on the workstation by the operator (the token is not reachable from
this session): see `docs/en/agents-github-readonly.md`, "Check".
