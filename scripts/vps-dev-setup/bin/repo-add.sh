#!/usr/bin/env bash
# repo-add: give the VPS clone + push access to one GitHub or GitLab repo, with a
# dedicated deploy key, then clone it.
#
#   repo-add <git-url>          # https://github.com/owner/repo, git@gitlab.com:group/sub/repo.git, ...
#   repo-add --list             # repos set up on this machine
#
# One key per repo: a leaked key only exposes its own repo, and each repo can be
# revoked alone. Keys have no passphrase (agents use them) and are readable by
# any process of this user: keep write access to the repos that need it.
#
# Run as spillway-agent, with a TTY (it waits while you add the key on the forge).
set -euo pipefail

REPOS_DIR="${REPOS_DIR:-$HOME/repos}"
KEYS_DIR="${KEYS_DIR:-$HOME/.ssh/repos}"
SSH_CONF_DIR="${SSH_CONF_DIR:-$HOME/.ssh/config.d}"
KNOWN_HOSTS_FILE="${KNOWN_HOSTS_FILE:-$HOME/.ssh/known_hosts.forges}"

# Host keys pinned from the forges' documentation (ED25519), so the first
# connection cannot be intercepted:
#   https://docs.github.com/en/authentication/keeping-your-account-and-data-secure/githubs-ssh-key-fingerprints
#   https://docs.gitlab.com/user/gitlab_com/
PINNED_HOST_KEYS='github.com ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl
gitlab.com ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAfuCHKVTjquxvt6CM6tdG4SLp1Btn/nOeHHE5UOzRdf'

# --- Layout guard (see spillway-migrate) -------------------------------------
# These tools refuse to run (exit code 3) when the machine's layout version differs
# from LAYOUT_VERSION; read-only subcommands still run, with a warning on stderr.
LAYOUT_VERSION=1
LAYOUT_VERSION_FILE="${LAYOUT_VERSION_FILE:-/etc/spillway/layout-version}"
MIGRATE_LOCK_FILE="${MIGRATE_LOCK_FILE:-/run/lock/spillway-migrate.lock}"
LAYOUT_EXIT_CODE=3

die() { printf 'ERROR: %s\n' "$*" >&2; exit 1; }

# --- Pure helpers (unit-tested in tests/repo-add.bats) ---------------------

# parse_url <url> -> prints "host path" (path without .git, may contain subgroups)
parse_url() {
  local url=$1 host path
  case "$url" in
    https://*)   url=${url#https://}; host=${url%%/*}; path=${url#*/} ;;
    ssh://git@*) url=${url#ssh://git@}; host=${url%%/*}; path=${url#*/} ;;
    git@*:*)     url=${url#git@}; host=${url%%:*}; path=${url#*:} ;;
    *) return 1 ;;
  esac
  path=${path%/}; path=${path%.git}
  case "$host" in github.com|gitlab.com) ;; *) return 1 ;; esac
  # owner/repo at least; only characters the forges allow in paths
  [[ "$path" == */* && "$path" =~ ^[A-Za-z0-9._/_-]+$ && "$path" != *..* ]] || return 1
  [[ "$host" != github.com || "$path" != */*/* ]] || return 1   # no subgroups on GitHub
  printf '%s %s\n' "$host" "$path"
}

# repo_alias <host> <path> -> SSH host alias, e.g. github-jane-doe-mywebsitev3
repo_alias() {
  local prefix=${1%%.*} slug
  slug=$(printf '%s' "$2" | tr '[:upper:]' '[:lower:]' | tr -c 'a-z0-9\n' '-' | tr -s '-')
  slug=${slug#-}; slug=${slug%-}
  printf '%s-%s\n' "$prefix" "$slug"
}

# deploy_key_url <host> <path> -> settings page where the deploy key is added
deploy_key_url() {
  case "$1" in
    github.com) printf 'https://github.com/%s/settings/keys/new\n' "$2" ;;
    gitlab.com) printf 'https://gitlab.com/%s/-/settings/repository#js-deploy-keys-settings\n' "$2" ;;
  esac
}

# compare_layout <current> <expected> -> equal|lower|higher|unknown
compare_layout() {
  local cur=$1 exp=$2
  if [[ ! "$cur" =~ ^[0-9]+$ ]]; then printf 'unknown\n'; return 0; fi
  if (( cur < exp )); then printf 'lower\n'; return 0; fi
  if (( cur > exp )); then printf 'higher\n'; return 0; fi
  printf 'equal\n'
}

# migration_lock_held -> 0 when another process holds the spillway-migrate lock
migration_lock_held() {
  [[ -e "$MIGRATE_LOCK_FILE" ]] || return 1
  ! ( flock -n 9 ) 9<"$MIGRATE_LOCK_FILE" 2>/dev/null
}

# require_layout <expected> -> 0 when the machine layout matches, 3 + a message otherwise
require_layout() {
  local expected=$1 current cmp
  if migration_lock_held; then
    printf 'layout check: migration in progress (%s held)\n' "$MIGRATE_LOCK_FILE" >&2
    return "$LAYOUT_EXIT_CODE"
  fi
  current=$(cat "$LAYOUT_VERSION_FILE" 2>/dev/null || true)
  cmp=$(compare_layout "$current" "$expected")
  case "$cmp" in
    equal) return 0 ;;
    lower)   printf "layout v%s, these tools expect v%s: the operator must run 'spillway-migrate apply'\n" "$current" "$expected" >&2 ;;
    higher)  printf 'layout v%s is newer than these tools (v%s): the operator must run spillway-update\n' "$current" "$expected" >&2 ;;
    unknown) printf 'layout version unknown: the operator must run spillway-update\n' >&2 ;;
  esac
  return "$LAYOUT_EXIT_CODE"
}

# --- Side effects ----------------------------------------------------------

ensure_ssh_layout() {
  install -d -m 700 "$HOME/.ssh" "$KEYS_DIR" "$SSH_CONF_DIR"
  printf '%s\n' "$PINNED_HOST_KEYS" > "$KNOWN_HOSTS_FILE"
  chmod 600 "$KNOWN_HOSTS_FILE"
  touch "$HOME/.ssh/config"; chmod 600 "$HOME/.ssh/config"
  # Include must come first in ~/.ssh/config to apply to every host.
  if ! grep -qxF "Include $SSH_CONF_DIR/*.conf" "$HOME/.ssh/config"; then
    { echo "Include $SSH_CONF_DIR/*.conf"; cat "$HOME/.ssh/config"; } > "$HOME/.ssh/config.tmp"
    mv "$HOME/.ssh/config.tmp" "$HOME/.ssh/config"
  fi
}

write_ssh_alias() { # alias host
  cat > "$SSH_CONF_DIR/$1.conf" <<EOF
# Managed by repo-add.
Host $1
    HostName $2
    User git
    IdentityFile $KEYS_DIR/$1
    IdentitiesOnly yes
    UserKnownHostsFile $KNOWN_HOSTS_FILE
    StrictHostKeyChecking yes
    HostKeyAlgorithms ssh-ed25519
EOF
  chmod 600 "$SSH_CONF_DIR/$1.conf"
}

list_repos() {
  local conf alias
  shopt -s nullglob
  for conf in "$SSH_CONF_DIR"/*.conf; do
    alias=$(basename "$conf" .conf)
    printf '%-50s %s\n' "$alias" "$(grep -rl "git@$alias:" "$REPOS_DIR"/*/*/.git/config "$REPOS_DIR"/*/*/*/.git/config 2>/dev/null | head -n1 | sed 's|/.git/config||')"
  done
}

main() {
  [[ $EUID -ne 0 ]] || die "run as the agent user, not root"
  [[ $# -ge 1 ]] || die "usage: repo-add <git-url> | repo-add --list"
  local read_only=0
  [[ "$1" == "--list" ]] && read_only=1
  if ! require_layout "$LAYOUT_VERSION"; then
    if (( read_only )); then
      printf 'WARNING: read-only command, continuing despite the layout message above\n' >&2
    else
      exit "$LAYOUT_EXIT_CODE"
    fi
  fi
  if [[ "$1" == "--list" ]]; then list_repos; return; fi
  [[ $# -eq 1 ]] || die "usage: repo-add <git-url> | repo-add --list"

  local parsed host path alias key remote target
  parsed=$(parse_url "$1") || die "unsupported URL: $1 (github.com or gitlab.com, owner/repo)"
  read -r host path <<<"$parsed"
  alias=$(repo_alias "$host" "$path")
  key="$KEYS_DIR/$alias"
  remote="git@$alias:$path.git"
  target="$REPOS_DIR/${host%%.*}/$path"

  ensure_ssh_layout
  write_ssh_alias "$alias" "$host"
  if [[ ! -f "$key" ]]; then
    ssh-keygen -q -t ed25519 -N '' -C "spillway-agent@$(hostname) $host/$path" -f "$key"
  fi

  if ! git ls-remote "$remote" &>/dev/null; then
    [[ -t 0 ]] || die "deploy key not accepted yet and no TTY to wait (use ssh -t)"
    cat <<EOF

Add this deploy key to $host/$path:
  1. Open: $(deploy_key_url "$host" "$path")
  2. Title: spillway-agent@$(hostname)
  3. Key:
$(cat "$key.pub")
  4. Tick "$( [[ $host == github.com ]] && echo 'Allow write access' || echo 'Grant write permissions to this key')"

EOF
    read -rp "Press Enter once the key is saved on $host... "
    git ls-remote "$remote" &>/dev/null || die "read access still refused, check the key on $host"
  fi
  echo "Read access: OK"

  if [[ -d "$target/.git" ]]; then
    git -C "$target" remote set-url origin "$remote"
    git -C "$target" fetch -q origin
  else
    install -d -m 700 "$(dirname "$target")"
    git clone -q "$remote" "$target"
  fi
  echo "Cloned: $target"

  # Read-only deploy keys are rejected when git-receive-pack starts, before any
  # ref is touched: a dry-run push to a throwaway ref tests write access safely.
  if git -C "$target" rev-parse -q --verify HEAD >/dev/null \
     && git -C "$target" push -q --dry-run origin HEAD:refs/heads/spillway-write-check &>/dev/null; then
    echo "Write access: OK"
  else
    echo "Write access: NOT confirmed (key added without write permission, or empty repo)"
  fi
  printf '\nSSH alias: %s\nRemote:    %s\n' "$alias" "$remote"
}

if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then main "$@"; fi
