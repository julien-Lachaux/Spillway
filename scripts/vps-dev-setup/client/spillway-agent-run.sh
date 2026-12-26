#!/usr/bin/env bash
# spillway-agent-run: start an agent command on the operator's workstation with the
# read-only GitHub token only, never with the operator's own credentials.
#
#   spillway-agent-run claude --agent reviewer
#   SPILLWAY_AGENT_TOKEN_FILE=/path/to/token spillway-agent-run <command> [args...]
#
# Fail closed: if the token file is missing, unreadable, empty, too open or does not hold
# a fine-grained token, the command is not started and the exit code is 78 (EX_CONFIG).
#
# In the child process:
# - GH_TOKEN holds the read-only token (gh gives it precedence over its stored login);
#   GITHUB_TOKEN and the enterprise variants are removed so they cannot take over.
# - SSH_AUTH_SOCK is removed: no SSH agent, so no push with the operator's loaded keys.
# - Git over HTTPS to github.com uses the read-only token: every credential helper from
#   the user's Git config is reset for the command, so Git never falls back to a stored
#   credential of the operator.
# - No credential prompt: GIT_ASKPASS is empty (Git then ignores core.askPass and SSH_ASKPASS),
#   GIT_TERMINAL_PROMPT is 0 and SSH_ASKPASS_REQUIRE is never. Without a credential, Git fails
#   instead of opening a window on the operator's screen.
#
# The token value is read with a shell builtin and only ever passed through the
# environment: it never appears in a command line, a log or a process list.
set -euo pipefail

SPILLWAY_AGENT_TOKEN_FILE="${SPILLWAY_AGENT_TOKEN_FILE:-$HOME/.config/agents-github/readonly.token}"

readonly EX_USAGE=64 EX_CONFIG=78

die() { printf 'spillway-agent-run: %s\n' "$1" >&2; exit "${2:-$EX_CONFIG}"; }

# --- Pure helpers ------------------------------------------------------------

# trim <string> -> string without leading/trailing whitespace (CR and LF included)
trim() {
  local s="$1"
  s="${s#"${s%%[![:space:]]*}"}"
  s="${s%"${s##*[![:space:]]}"}"
  printf '%s' "$s"
}

# token_shape_ok <token> -> success for a GitHub fine-grained token (github_pat_...).
# Classic tokens (ghp_...) cannot be limited to read-only per repository: refuse them.
token_shape_ok() { [[ "$1" =~ ^github_pat_[A-Za-z0-9_]{20,}$ ]]; }

# mode_private <octal mode> -> success when neither group nor others have any access
mode_private() { [[ "$1" =~ ^[0-7]*[0-7]00$ ]]; }

# git_config_env -> NUL-separated KEY=VALUE pairs, command-scope Git config that resets
# every credential helper (generic and github.com-specific, as `gh auth setup-git` writes)
# and answers github.com with the token from the environment (never its value).
git_config_env() {
  # shellcheck disable=SC2016 # $GH_TOKEN must expand in the helper, not here
  local helper='!f() { test "$1" = get || exit 0; printf "username=x-access-token\npassword=%s\n" "$GH_TOKEN"; }; f'
  local -a kv=(
    credential.helper ''
    credential.https://github.com.helper ''
    credential.https://gist.github.com.helper ''
    credential.https://github.com.helper "$helper"
  )
  local i n=$(( ${#kv[@]} / 2 ))
  printf 'GIT_CONFIG_COUNT=%s\0' "$n"
  for (( i = 0; i < n; i++ )); do
    printf 'GIT_CONFIG_KEY_%s=%s\0GIT_CONFIG_VALUE_%s=%s\0' "$i" "${kv[2*i]}" "$i" "${kv[2*i+1]}"
  done
}

# --- Token -------------------------------------------------------------------

# read_token <file> -> prints the token, or dies (fail closed)
read_token() {
  local file="$1" mode raw token
  [[ -n "$file" ]] || die "SPILLWAY_AGENT_TOKEN_FILE is empty"
  [[ -e "$file" ]] || die "token file not found: $file (agent not started)"
  [[ -f "$file" && ! -L "$file" ]] || die "token file is not a regular file: $file (agent not started)"
  [[ -r "$file" ]] || die "token file is not readable: $file (agent not started)"
  mode=$(stat -c '%a' -- "$file" 2>/dev/null || stat -f '%Lp' -- "$file") \
    || die "cannot stat token file: $file (agent not started)"
  mode_private "$mode" || die "token file mode $mode is too open, expected 600: chmod 600 $file (agent not started)"
  raw=$(<"$file") || die "cannot read token file: $file (agent not started)"
  token=$(trim "$raw")
  [[ -n "$token" ]] || die "token file is empty: $file (agent not started)"
  token_shape_ok "$token" || die "token file does not hold a fine-grained GitHub token (github_pat_...): $file (agent not started)"
  printf '%s' "$token"
}

main() {
  [[ "${1:-}" == "--" ]] && shift
  [[ $# -ge 1 ]] || die "usage: spillway-agent-run [--] <command> [args...]" "$EX_USAGE"
  # A leading option or NAME=VALUE would be taken by `env` instead of run as the command.
  [[ "$1" != -* && "$1" != *=* ]] || die "usage: spillway-agent-run [--] <command> [args...]" "$EX_USAGE"

  local token
  token=$(read_token "$SPILLWAY_AGENT_TOKEN_FILE") || exit "$EX_CONFIG"

  local -a gitenv=()
  mapfile -d '' gitenv < <(git_config_env)

  # GH_TOKEN goes through the environment of `env`, not its arguments.
  GH_TOKEN="$token" exec env \
    -u SSH_AUTH_SOCK -u GITHUB_TOKEN -u GH_ENTERPRISE_TOKEN -u GITHUB_ENTERPRISE_TOKEN \
    -u SSH_ASKPASS -- GIT_ASKPASS= GIT_TERMINAL_PROMPT=0 SSH_ASKPASS_REQUIRE=never \
    "${gitenv[@]}" "$@"
}

if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then main "$@"; fi
