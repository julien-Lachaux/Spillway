#!/usr/bin/env bash
# repo-add: give the VPS clone + push access to one GitHub or GitLab repo, with a
# dedicated deploy key, then clone it.
#
#   repo-add <git-url> [--group <group>]   # https://github.com/owner/repo, git@gitlab.com:group/sub/repo.git, ...
#   repo-add --list                         # projects set up on this machine
#
# One key per repo: a leaked key only exposes its own repo, and each repo can be
# revoked alone. Keys have no passphrase (agents use them) and are readable by
# any process of this user: keep write access to the repos that need it.
#
# Run as spillway-agent, with a TTY (it waits while you add the key on the forge).
set -euo pipefail

# Settings helper: next to this script, in the repo and once installed.
SETTINGS_LIB="$(dirname "${BASH_SOURCE[0]}")/spillway-settings"
[[ -r "$SETTINGS_LIB" ]] || SETTINGS_LIB="$SETTINGS_LIB.sh"
# shellcheck source=spillway-settings.sh
. "$SETTINGS_LIB"
adopt_former SPILLWAY_LIMITS_FILE SPILLWAY_KEYS_DIR SPILLWAY_SSH_CONF_DIR \
  SPILLWAY_KNOWN_HOSTS_FILE SPILLWAY_LAYOUT_VERSION_FILE SPILLWAY_MIGRATE_LOCK_FILE

SPILLWAY_LIMITS_FILE="${SPILLWAY_LIMITS_FILE:-/etc/spillway/environment.conf}"
SPILLWAY_KEYS_DIR="${SPILLWAY_KEYS_DIR:-$HOME/.ssh/repos}"
SPILLWAY_SSH_CONF_DIR="${SPILLWAY_SSH_CONF_DIR:-$HOME/.ssh/config.d}"
SPILLWAY_KNOWN_HOSTS_FILE="${SPILLWAY_KNOWN_HOSTS_FILE:-$HOME/.ssh/known_hosts.forges}"

# Host keys pinned from the forges' documentation (ED25519), so the first
# connection cannot be intercepted:
#   https://docs.github.com/en/authentication/keeping-your-account-and-data-secure/githubs-ssh-key-fingerprints
#   https://docs.gitlab.com/user/gitlab_com/
PINNED_HOST_KEYS='github.com ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl
gitlab.com ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAfuCHKVTjquxvt6CM6tdG4SLp1Btn/nOeHHE5UOzRdf'

# --- Layout guard (see spillway-migrate) -------------------------------------
# These tools refuse to run (exit code 3) when the machine's layout version differs
# from LAYOUT_VERSION; read-only subcommands still run, with a warning on stderr.
LAYOUT_VERSION=5
SPILLWAY_LAYOUT_VERSION_FILE="${SPILLWAY_LAYOUT_VERSION_FILE:-/etc/spillway/layout-version}"
SPILLWAY_MIGRATE_LOCK_FILE="${SPILLWAY_MIGRATE_LOCK_FILE:-/run/spillway/spillway-migrate.lock}"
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

# spillway_root -> projects root: $SPILLWAY_ROOT, then SPILLWAY_ROOT in the conf
# file, then $HOME/spillway. Must be an absolute path without "..".
spillway_root() {
  local root="${SPILLWAY_ROOT:-}"
  [[ -n "$root" ]] || root=$(conf_get "$SPILLWAY_LIMITS_FILE" SPILLWAY_ROOT)
  root="${root:-$HOME/spillway}"
  case "$root" in /*) ;; *) return 1 ;; esac
  [[ "$root" != *".."* ]] || return 1
  printf '%s\n' "$root"
}

# project_name <forge-path> -> last segment (git@github.com:o/my_site.git -> my_site)
project_name() {
  local p=${1%/}
  p=${p%.git}
  printf '%s\n' "${p##*/}"
}

# project_dir <root> <group> <project> -> the project folder
project_dir() {
  if [[ -n "$2" ]]; then printf '%s/%s/%s\n' "$1" "$2" "$3"
  else printf '%s/%s\n' "$1" "$3"; fi
}

# origin_alias <repo-dir> -> SSH host alias of the origin remote (git@<alias>:...)
origin_alias() {
  local url
  url=$(git -C "$1" remote get-url origin 2>/dev/null) || return 1
  case "$url" in
    git@*:*) url=${url#git@}; printf '%s\n' "${url%%:*}" ;;
    *) return 1 ;;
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
  [[ -e "$SPILLWAY_MIGRATE_LOCK_FILE" ]] || return 1
  ! ( flock -n 9 ) 9<"$SPILLWAY_MIGRATE_LOCK_FILE" 2>/dev/null
}

# require_layout <expected> -> 0 when the machine layout matches, 3 + a message otherwise
require_layout() {
  local expected=$1 current cmp
  if migration_lock_held; then
    printf 'layout check: migration in progress (%s held)\n' "$SPILLWAY_MIGRATE_LOCK_FILE" >&2
    return "$LAYOUT_EXIT_CODE"
  fi
  current=$(cat "$SPILLWAY_LAYOUT_VERSION_FILE" 2>/dev/null || true)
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
  install -d -m 700 "$HOME/.ssh" "$SPILLWAY_KEYS_DIR" "$SPILLWAY_SSH_CONF_DIR"
  printf '%s\n' "$PINNED_HOST_KEYS" > "$SPILLWAY_KNOWN_HOSTS_FILE"
  chmod 600 "$SPILLWAY_KNOWN_HOSTS_FILE"
  touch "$HOME/.ssh/config"; chmod 600 "$HOME/.ssh/config"
  # Include must come first in ~/.ssh/config to apply to every host.
  if ! grep -qxF "Include $SPILLWAY_SSH_CONF_DIR/*.conf" "$HOME/.ssh/config"; then
    { echo "Include $SPILLWAY_SSH_CONF_DIR/*.conf"; cat "$HOME/.ssh/config"; } > "$HOME/.ssh/config.tmp"
    mv "$HOME/.ssh/config.tmp" "$HOME/.ssh/config"
  fi
}

write_ssh_alias() { # alias host
  cat > "$SPILLWAY_SSH_CONF_DIR/$1.conf" <<EOF
# Managed by repo-add.
Host $1
    HostName $2
    User git
    IdentityFile $SPILLWAY_KEYS_DIR/$1
    IdentitiesOnly yes
    UserKnownHostsFile $SPILLWAY_KNOWN_HOSTS_FILE
    StrictHostKeyChecking yes
    HostKeyAlgorithms ssh-ed25519
EOF
  chmod 600 "$SPILLWAY_SSH_CONF_DIR/$1.conf"
}

list_repos() {
  local root d g ref alias
  root=$(spillway_root) || die "invalid SPILLWAY_ROOT: must be an absolute path without '..'"
  shopt -s nullglob
  for d in "$root"/*/; do
    d=${d%/}
    if [[ -f "$d/.spillway-group" ]]; then
      for g in "$d"/*/; do
        g=${g%/}
        [[ -d "$g/repo/.git" ]] || continue
        ref="$(basename "$d")/$(basename "$g")"
        alias=$(origin_alias "$g/repo") || alias='?'
        printf '%-40s %s\n' "$ref" "$alias"
      done
    elif [[ -d "$d/repo/.git" ]]; then
      alias=$(origin_alias "$d/repo") || alias='?'
      printf '%-40s %s\n' "$(basename "$d")" "$alias"
    fi
  done
  shopt -u nullglob
}

main() {
  [[ $EUID -ne 0 ]] || die "run as the agent user, not root"
  local url="" group="" read_only=0
  while [[ $# -gt 0 ]]; do
    case "$1" in
      --list) read_only=1; shift ;;
      --group) group=${2:?--group needs a name}; shift 2 ;;
      -h|--help) echo "usage: repo-add <git-url> [--group <group>] | repo-add --list"; exit 0 ;;
      *) [[ -z "$url" ]] || die "unexpected argument: $1"; url=$1; shift ;;
    esac
  done
  if ! require_layout "$LAYOUT_VERSION"; then
    if (( read_only )); then
      printf 'WARNING: read-only command, continuing despite the layout message above\n' >&2
    else
      exit "$LAYOUT_EXIT_CODE"
    fi
  fi
  if (( read_only )); then list_repos; return; fi
  [[ -n "$url" ]] || die "usage: repo-add <git-url> [--group <group>] | repo-add --list"

  local root parsed host path alias key remote project pdir target old_remote
  root=$(spillway_root) || die "invalid SPILLWAY_ROOT: must be an absolute path without '..'"
  parsed=$(parse_url "$url") || die "unsupported URL: $url (github.com or gitlab.com, owner/repo)"
  read -r host path <<<"$parsed"
  alias=$(repo_alias "$host" "$path")
  key="$SPILLWAY_KEYS_DIR/$alias"
  remote="git@$alias:$path.git"
  project=$(project_name "$path")

  # A group name must not be a project name at the root, and the other way round.
  if [[ -n "$group" ]]; then
    [[ "$group" =~ ^[A-Za-z0-9._-]+$ && "$group" != *..* ]] || die "invalid group name: $group"
    [[ ! -d "$root/$group/repo" ]] || die "'$group' is already a project at the root; choose another group name"
  else
    [[ ! -f "$root/$project/.spillway-group" ]] || die "'$project' is already a group; use --group or another project name"
  fi
  pdir=$(project_dir "$root" "$group" "$project")
  target="$pdir/repo"
  # Same place, different origin: refuse (that is what groups are for).
  if [[ -d "$target/.git" ]]; then
    old_remote=$(git -C "$target" remote get-url origin 2>/dev/null || true)
    [[ "$old_remote" == "$remote" ]] || die "a different repo already lives at $target (origin: $old_remote); use --group to place '$project' in a group"
  fi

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
    install -d -m 700 "$pdir"
    if [[ -n "$group" && ! -f "$root/$group/.spillway-group" ]]; then
      install -d -m 700 "$root/$group"
      touch "$root/$group/.spillway-group"
    fi
    git clone -q "$remote" "$target"
  fi
  install -d -m 700 "$pdir/worktrees" "$pdir/briefs"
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
