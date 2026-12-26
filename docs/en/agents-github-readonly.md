# Read-only GitHub access for agents

[Français](../fr/agents-github-readonly.md)

Agents read GitHub (pull requests, runs, `git fetch`) with a **read-only fine-grained token**.
GitHub itself refuses their writes. Only the operator's own session writes to GitHub.

## Where the token lives

| | |
|---|---|
| File | `~/.config/agents-github/readonly.token` on the operator's workstation |
| Modes | file `600`, folder `700` |
| Override | `SPILLWAY_AGENT_TOKEN_FILE=/other/path` (one variable, read by the launcher only) |
| Token | fine-grained (`github_pat_...`), read-only: Contents, Pull requests, Actions, Commit statuses (+ Metadata). No account permission. ~90 days |

Never in a repository, a command line, a herdr config, a log or an environment file.

## Launching an agent

Every agent on the workstation starts through `spillway-agent-run`:

```bash
spillway-agent-run claude --agent reviewer
spillway-agent-run -- <command> [args...]
```

Install it **root-owned**, so that an agent cannot change the launcher of the next session:

```bash
sudo install -m 755 scripts/vps-dev-setup/client/spillway-agent-run.sh /usr/local/bin/spillway-agent-run
```

In a herdr tab, replace the inline `sh -c '...GH_TOKEN=$(cat ...)...'` with:

```sh
exec env PATH=<...> spillway-agent-run claude --agent <role> ...
```

What the launcher does:

- Reads the file with a shell builtin; refuses with exit code **78** and a message on stderr
  (`spillway-agent-run: token file not found: ... (agent not started)`) if the file is missing,
  not a regular file, unreadable, empty, readable by group or others, or not a fine-grained
  token. The agent never starts on the operator's credentials.
- Child environment: `GH_TOKEN` set; `SSH_AUTH_SOCK`, `GITHUB_TOKEN`, `GH_ENTERPRISE_TOKEN`,
  `GITHUB_ENTERPRISE_TOKEN` removed.
- Git: every credential helper from the user's config is reset for the child, and HTTPS to
  github.com answers with `GH_TOKEN`. Other hosts get no credential. Git and ssh never open a
  credential window (`GIT_ASKPASS` empty, `SSH_ASKPASS` removed, `SSH_ASKPASS_REQUIRE=never`,
  `GIT_TERMINAL_PROMPT=0`): the command fails instead.
- Exit code 64 on a usage error; otherwise the agent's own exit code.

## Rotating the token (at expiry)

1. On GitHub, create the new fine-grained token with the **same** permissions and repositories
   (or "Regenerate" the existing one).
2. Write it without echo, history or clipboard, atomically:

   ```bash
   ( umask 077; IFS= read -rs -p 'token: ' t && echo \
     && printf '%s\n' "$t" >~/.config/agents-github/readonly.token.new \
     && mv ~/.config/agents-github/readonly.token.new ~/.config/agents-github/readonly.token )
   ```

3. Restart the agent tabs: a running agent keeps the old token in its environment.
4. Revoke the old token on GitHub (if you did not regenerate it), then run the checks below.

## Check

From an agent session (started with `spillway-agent-run`), on the workstation:

```bash
gh auth status                       # account via GH_TOKEN, token github_pat_****
gh pr list -R <owner>/Spillway       # succeeds
gh api -X POST repos/<owner>/Spillway/labels -f name=test-jeton-ro --silent
# expected: Resource not accessible by personal access token (HTTP 403)
# if it succeeds: delete the label (from your own session) and stop, the token is wrong
git push --dry-run https://github.com/<owner>/Spillway.git HEAD:refs/heads/ro-check
# expected: 403 / "Permission ... denied"
ssh-add -l                           # expected: "Could not open a connection to your authentication agent"
```

Do **not** use `gh api repos/<repo> --jq .permissions` as proof: it shows the operator's role on
the repository, not the token's rights.

Fail closed, from a normal shell:

```bash
mv ~/.config/agents-github/readonly.token{,.off}
spillway-agent-run claude; echo "exit=$?"    # message, exit=78, no session
mv ~/.config/agents-github/readonly.token{.off,}
```

On the VPS (`spillway-agent`), no GitHub token should exist:

```bash
ssh dev-server-1 'env | grep -cE "^(GH|GITHUB)_TOKEN="; command -v gh; ls ~/.config/gh 2>&1; git config --global --get-regexp "^credential" ; repo-add --list'
```

## Limits (read before trusting this)

The launcher stops agents from **using** the operator's credentials by accident. It does not stop
a hostile model from **fetching** them, because on the workstation agents run as the operator's
Unix user:

- `gh` stores its token in the keyring (or in `~/.config/gh/hosts.yml` with
  `--insecure-storage`): any process of the user can read both. Check with `gh auth status`
  (from your own shell) that it says `(keyring)`, never a file.
- SSH keys in `~/.ssh` without a passphrase work without the agent: give every key a passphrase,
  so that removing `SSH_AUTH_SOCK` really removes SSH push.
- Such a key cannot sign the commits of an agent without a terminal (`gpg.format = ssh`): nothing
  can ask for its passphrase, so `git commit` fails. Turn `commit.gpgsign` off in the repositories
  of the agents and sign yourself, rather than use a key without a passphrase.
- `/proc/<pid>/environ` of the operator's other processes is readable by the agents.

Real isolation needs a separate Unix user or a container per agent with only its worktree and
the token file mounted (planned for the VPS). Model output is untrusted: keep the token
read-only, scoped to the repositories that need it, and short-lived.
