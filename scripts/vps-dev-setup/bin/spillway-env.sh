#!/usr/bin/env bash
# spillway-env: one Git branch = one isolated environment with its own URL.
#
#   spillway-env up <project-ref|repo-dir> <branch> [--base <ref>]   create worktree + env, print URL
#   spillway-env down <slug>                              remove env, route and worktree (branch kept)
#   spillway-env ls [--json]                              list environments
#   spillway-env stats <slug>                             CPU / RAM of the env's containers
#
# Contract with the project (the per-project layer, language-agnostic):
#   - the repo provides an executable hook `.spillway/env.sh up|down`, run from the worktree;
#   - it receives SPILLWAY_ENV_SLUG, SPILLWAY_ENV_NAME (env-<slug>), SPILLWAY_ENV_HOST,
#     SPILLWAY_ENV_URL and SPILLWAY_EDGE_NETWORK (edge);
#   - every container it starts is named "env-<slug>-..." (compose: project name env-<slug>);
#   - the web entry point joins the edge network with the alias "env-<slug>-web" and serves
#     plain HTTP on port 80 (Traefik terminates TLS);
#   - `down` removes everything it created, volumes included (databases are disposable).
# This tool owns: slug, worktree, Traefik route, the cap on simultaneous envs, state.
#
# Run as spillway-agent.
set -euo pipefail

DEV_DOMAIN="${DEV_DOMAIN:?set DEV_DOMAIN to the dev domain, e.g. dev.example.com}"
EDGE_NETWORK="${EDGE_NETWORK:-edge}"
ROUTES_DIR="${ROUTES_DIR:-$HOME/.config/spillway/traefik/routes}"
STATE_DIR="${STATE_DIR:-$HOME/.local/state/spillway/envs}"
# Per-environment limits (decision: configurable per environment, shared by all projects),
# in a root-owned file so agents cannot raise them.
LIMITS_FILE="${LIMITS_FILE:-/etc/spillway/environment.conf}"
DEFAULT_MAX_ENVS=4
WAIT_SECONDS="${SPILLWAY_ENV_WAIT:-600}"
SLUG_MAX=40
HOOK=".spillway/env.sh"

# --- Layout guard (see spillway-migrate) -------------------------------------
# These tools refuse to run (exit code 3) when the machine's layout version differs
# from LAYOUT_VERSION; read-only subcommands still run, with a warning on stderr.
LAYOUT_VERSION=2
LAYOUT_VERSION_FILE="${LAYOUT_VERSION_FILE:-/etc/spillway/layout-version}"
MIGRATE_LOCK_FILE="${MIGRATE_LOCK_FILE:-/run/spillway/spillway-migrate.lock}"
LAYOUT_EXIT_CODE=3

log() { printf '[spillway-env] %s\n' "$*" >&2; }
die() { printf '[spillway-env] ERROR: %s\n' "$*" >&2; exit 1; }

# --- Pure helpers (unit-tested in tests/spillway-env.bats) -----------------

# slugify <branch> -> DNS-safe label. Long or emptied names get a short hash
# suffix so two different branches never truncate to the same slug.
slugify() {
  local branch=$1 slug hash
  slug=$(printf '%s' "$branch" | tr '[:upper:]' '[:lower:]' | tr -c 'a-z0-9\n' '-' | tr -s '-')
  slug=${slug#-}; slug=${slug%-}
  if [[ -z "$slug" || ${#slug} -gt $SLUG_MAX ]]; then
    hash=$(printf '%s' "$branch" | sha1sum | cut -c1-6)
    slug=${slug:0:$((SLUG_MAX - 7))}; slug=${slug%-}
    slug="${slug:+$slug-}$hash"
  fi
  printf '%s\n' "$slug"
}

# route_yaml <slug> <host> -> Traefik dynamic configuration for one env
route_yaml() {
  cat <<EOF
# Managed by spillway-env - removed by 'spillway-env down $1'.
http:
  routers:
    env-$1:
      rule: "Host(\`$2\`)"
      entryPoints: [websecure]
      service: env-$1
  services:
    env-$1:
      loadBalancer:
        servers:
          - url: "http://env-$1-web:80"
EOF
}

# max_envs <limits-file> -> MAX_ENVS from the file, default otherwise
max_envs() {
  local value
  value=$(sed -n 's/^MAX_ENVS=\([0-9][0-9]*\)$/\1/p' "$1" 2>/dev/null | tail -n1)
  printf '%s\n' "${value:-$DEFAULT_MAX_ENVS}"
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
    printf '[spillway-env] layout check: migration in progress (%s held)\n' "$MIGRATE_LOCK_FILE" >&2
    return "$LAYOUT_EXIT_CODE"
  fi
  current=$(cat "$LAYOUT_VERSION_FILE" 2>/dev/null || true)
  cmp=$(compare_layout "$current" "$expected")
  case "$cmp" in
    equal) return 0 ;;
    lower)   printf "[spillway-env] layout v%s, these tools expect v%s: the operator must run 'spillway-migrate apply'\n" "$current" "$expected" >&2 ;;
    higher)  printf '[spillway-env] layout v%s is newer than these tools (v%s): the operator must run spillway-update\n' "$current" "$expected" >&2 ;;
    unknown) printf '[spillway-env] layout version unknown: the operator must run spillway-update\n' >&2 ;;
  esac
  return "$LAYOUT_EXIT_CODE"
}

# conf_get <file> <key> -> value of the last KEY=value line ([A-Za-z0-9._/-]+), empty if none
conf_get() {
  sed -n "s/^$2=\\([A-Za-z0-9._/-][A-Za-z0-9._/-]*\\)$/\\1/p" "$1" 2>/dev/null | tail -n1
}

# spillway_root -> projects root: $SPILLWAY_ROOT, then SPILLWAY_ROOT in the conf
# file, then $HOME/spillway. Must be an absolute path without "..".
spillway_root() {
  local root="${SPILLWAY_ROOT:-}"
  [[ -n "$root" ]] || root=$(conf_get "$LIMITS_FILE" SPILLWAY_ROOT)
  root="${root:-$HOME/spillway}"
  case "$root" in /*) ;; *) return 1 ;; esac
  [[ "$root" != *".."* ]] || return 1
  printf '%s\n' "$root"
}

# project_dir <root> <group> <project> -> the project folder
project_dir() {
  if [[ -n "$2" ]]; then printf '%s/%s/%s\n' "$1" "$2" "$3"
  else printf '%s/%s\n' "$1" "$3"; fi
}

# find_projects <root> <name> -> every project dir (root level and in groups) called <name>
find_projects() {
  local root=$1 name=$2 d
  shopt -s nullglob
  for d in "$root"/*/; do
    d=${d%/}
    [[ -d "$d/repo" && ! -f "$d/.spillway-group" && "$(basename "$d")" == "$name" ]] && printf '%s\n' "$d"
  done
  for d in "$root"/*/; do
    d=${d%/}
    [[ -f "$d/.spillway-group" ]] || continue
    local g
    for g in "$d"/*/; do
      g=${g%/}
      [[ -d "$g/repo" && "$(basename "$g")" == "$name" ]] && printf '%s\n' "$g"
    done
  done
  shopt -u nullglob
}

# resolve_project <root> <ref> -> project dir. <group>/<project>, or a bare name that
# resolves to exactly one project; ambiguous names are listed on stderr and refused.
resolve_project() {
  local root=$1 ref=$2 d group project candidates n
  if [[ "$ref" == */* ]]; then
    group=${ref%%/*}; project=${ref#*/}
    [[ "$project" != */* ]] || return 1
    d=$(project_dir "$root" "$group" "$project")
    [[ -f "$root/$group/.spillway-group" && -d "$d/repo" ]] || return 1
    printf '%s\n' "$d"; return 0
  fi
  candidates=$(find_projects "$root" "$ref")
  n=$(printf '%s\n' "$candidates" | grep -c . || true)
  if (( n == 1 )); then printf '%s\n' "$candidates"; return 0; fi
  if (( n > 1 )); then
    printf 'ambiguous project name "%s":' "$ref" >&2
    while IFS= read -r d; do
      if [[ -f "$(dirname "$d")/.spillway-group" ]]; then
        printf ' %s/%s' "$(basename "$(dirname "$d")")" "$(basename "$d")" >&2
      else
        printf ' %s' "$(basename "$d")" >&2
      fi
    done <<< "$candidates"
    printf '\n' >&2
  fi
  return 1
}

# project_of_repo <root> <toplevel> -> project dir when toplevel is
# <root>/<project>/repo or <root>/<group>/<project>/repo (group with its marker)
project_of_repo() {
  local root=$1 toplevel=$2 pdir parent
  [[ "$toplevel" == "$root"/*/repo ]] || return 1
  pdir=${toplevel%/repo}
  parent=$(dirname "$pdir")
  if [[ "$parent" == "$root" ]]; then
    [[ -f "$pdir/.spillway-group" ]] && return 1   # a group is not a project
    printf '%s\n' "$pdir"; return 0
  fi
  [[ "$(dirname "$parent")" == "$root" && -f "$parent/.spillway-group" ]] || return 1
  printf '%s\n' "$pdir"; return 0
}

# --- State -----------------------------------------------------------------

state_file() { printf '%s/%s.env\n' "$STATE_DIR" "$1"; }
state_get() { sed -n "s/^$2=//p" "$(state_file "$1")"; }
env_count() { find "$STATE_DIR" -maxdepth 1 -name '*.env' 2>/dev/null | wc -l; }

run_hook() { # action slug worktree
  local host="$2.$DEV_DOMAIN"
  [[ -x "$3/$HOOK" ]] || die "$3/$HOOK missing or not executable (see contract in spillway-env --help)"
  ( cd "$3" && SPILLWAY_ENV_SLUG="$2" SPILLWAY_ENV_NAME="env-$2" SPILLWAY_ENV_HOST="$host" \
      SPILLWAY_ENV_URL="https://$host" SPILLWAY_EDGE_NETWORK="$EDGE_NETWORK" "./$HOOK" "$1" )
}

# HTTP status of the env as Traefik serves it, from the VPS itself (nftables
# redirects local 443 to Traefik).
env_status() {
  curl -s -o /dev/null -w '%{http_code}' --max-time 10 --resolve "$1:443:127.0.0.1" "https://$1/" || true
}

# --- Commands --------------------------------------------------------------

cmd_up() {
  local repo="" branch="" base="" slug host worktree
  while [[ $# -gt 0 ]]; do
    case "$1" in
      --base) base=${2:?--base needs a ref}; shift 2 ;;
      *) if [[ -z "$repo" ]]; then repo=$1; elif [[ -z "$branch" ]]; then branch=$1; else die "unexpected argument: $1"; fi; shift ;;
    esac
  done
  [[ -n "$repo" && -n "$branch" ]] || die "usage: spillway-env up <project-ref|repo-dir> <branch> [--base <ref>]"
  local root pdir toplevel
  root=$(spillway_root) || die "invalid SPILLWAY_ROOT: must be an absolute path without '..'"
  if [[ -d "$repo" ]]; then
    toplevel=$(cd "$repo" 2>/dev/null && git rev-parse --show-toplevel) || die "$repo is not a Git repository"
    pdir=$(project_of_repo "$root" "$toplevel") \
      || die "$toplevel is not a Spillway project ($root/[<group>/]<project>/repo); clone it with repo-add"
  else
    pdir=$(resolve_project "$root" "$repo") || die "unknown project '$repo' (see repo-add --list)"
    toplevel="$pdir/repo"
  fi
  repo=$toplevel
  git check-ref-format --branch "$branch" >/dev/null || die "invalid branch name: $branch"

  slug=$(slugify "$branch")
  host="$slug.$DEV_DOMAIN"
  install -d -m 700 "$STATE_DIR" "$ROUTES_DIR" "$pdir/worktrees"

  if [[ -f "$(state_file "$slug")" ]]; then
    [[ "$(state_get "$slug" BRANCH)" == "$branch" && "$(state_get "$slug" REPO)" == "$repo" ]] \
      || die "slug '$slug' is already used by $(state_get "$slug" REPO) $(state_get "$slug" BRANCH)"
    log "environment $slug already exists, re-running the project hook"
    worktree=$(state_get "$slug" WORKTREE)
  else
    local limit; limit=$(max_envs "$LIMITS_FILE")
    (( $(env_count) < limit )) || die "limit reached: $limit environments (MAX_ENVS in $LIMITS_FILE); remove one with 'spillway-env down <slug>'"

    worktree="$pdir/worktrees/$slug"
    git -C "$repo" remote get-url origin &>/dev/null && git -C "$repo" fetch -q origin
    if git -C "$repo" show-ref -q --verify "refs/heads/$branch"; then
      git -C "$repo" worktree add -q "$worktree" "$branch"
    elif git -C "$repo" show-ref -q --verify "refs/remotes/origin/$branch"; then
      git -C "$repo" worktree add -q --track -b "$branch" "$worktree" "origin/$branch"
    else
      base=${base:-$(git -C "$repo" symbolic-ref -q --short refs/remotes/origin/HEAD || git -C "$repo" rev-parse --abbrev-ref HEAD)}
      git -C "$repo" worktree add -q -b "$branch" "$worktree" "$base"
    fi
    printf 'REPO=%s\nBRANCH=%s\nWORKTREE=%s\nHOST=%s\nCREATED=%s\n' \
      "$repo" "$branch" "$worktree" "$host" "$(date -u +%FT%TZ)" > "$(state_file "$slug")"
  fi

  # Pre-accept Claude Code's "Trust this repository" for agents started in the worktree.
  if command -v claude-trust >/dev/null; then
    claude-trust "$worktree" >/dev/null || log "claude-trust failed; agents will ask to trust $worktree"
  fi

  log "starting the project environment ($HOOK up)"
  run_hook up "$slug" "$worktree" || die "project hook failed; inspect, then 'spillway-env down $slug'"

  route_yaml "$slug" "$host" > "$ROUTES_DIR/env-$slug.yml.tmp"
  mv "$ROUTES_DIR/env-$slug.yml.tmp" "$ROUTES_DIR/env-$slug.yml"

  log "waiting for https://$host (up to ${WAIT_SECONDS}s)"
  local status="" waited=0
  while (( waited < WAIT_SECONDS )); do
    status=$(env_status "$host")
    case "$status" in 000|404|502|503|504) sleep 5; waited=$((waited + 5)) ;; *) break ;; esac
  done
  case "$status" in
    000|404|502|503|504) die "https://$host still answers $status; check the containers of env-$slug" ;;
  esac
  printf 'https://%s\n' "$host"
}

cmd_down() {
  local slug=${1:-}
  [[ -n "$slug" && -f "$(state_file "$slug")" ]] || die "unknown environment: ${slug:-<none>} (see spillway-env ls)"
  local repo worktree
  repo=$(state_get "$slug" REPO); worktree=$(state_get "$slug" WORKTREE)

  rm -f "$ROUTES_DIR/env-$slug.yml"
  if [[ -d "$worktree" ]]; then
    run_hook down "$slug" "$worktree" || log "project hook 'down' failed, removing leftover containers"
  fi
  # Safety net: whatever the hook left behind under the env's name prefix.
  podman ps -aq --filter "name=^env-$slug-" | xargs -r podman rm -f >/dev/null
  podman volume ls -q --filter "name=^env-$slug-" | xargs -r podman volume rm -f >/dev/null
  podman network ls -q --filter "name=^env-$slug-" | xargs -r podman network rm -f >/dev/null
  if [[ -d "$worktree" ]]; then
    git -C "$repo" worktree remove --force "$worktree" || log "could not remove worktree $worktree"
  fi
  git -C "$repo" worktree prune
  rm -f "$(state_file "$slug")"
  log "environment $slug removed (branch kept)"
}

cmd_ls() {
  local json=${1:-} f slug first=1 running
  shopt -s nullglob
  [[ "$json" == --json ]] && printf '['
  [[ "$json" == --json ]] || printf '%-42s %-30s %-10s %s\n' SLUG BRANCH CONTAINERS URL
  for f in "$STATE_DIR"/*.env; do
    slug=$(basename "$f" .env)
    running=$(podman ps -q --filter "name=^env-$slug-" | wc -l)
    if [[ "$json" == --json ]]; then
      (( first )) || printf ','
      first=0
      printf '{"slug":"%s","branch":"%s","containers":%d,"url":"https://%s","worktree":"%s"}' \
        "$slug" "$(state_get "$slug" BRANCH)" "$running" "$(state_get "$slug" HOST)" "$(state_get "$slug" WORKTREE)"
    else
      printf '%-42s %-30s %-10s https://%s\n' "$slug" "$(state_get "$slug" BRANCH)" "$running" "$(state_get "$slug" HOST)"
    fi
  done
  [[ "$json" == --json ]] && printf ']\n'
  return 0
}

cmd_stats() {
  local slug=${1:-}
  [[ -n "$slug" && -f "$(state_file "$slug")" ]] || die "unknown environment: ${slug:-<none>}"
  local ids
  mapfile -t ids < <(podman ps -q --filter "name=^env-$slug-")
  (( ${#ids[@]} )) || { log "no running container for $slug"; return 0; }
  podman stats --no-stream --format 'table {{.Name}}\t{{.CPUPerc}}\t{{.MemUsage}}\t{{.PIDs}}' "${ids[@]}"
}

main() {
  [[ $EUID -ne 0 || "${SPILLWAY_ALLOW_ROOT:-}" == 1 ]] || die "run as the agent user, not root"
  local cmd=${1:-}; shift || true
  # Help reads nothing on the machine: answer it before the layout guard.
  case "$cmd" in
    -h|--help|help|"") sed -n '2,23p' "$0" | sed 's/^# \{0,1\}//'; return 0 ;;
  esac
  local read_only=0
  # ls and stats only read: they keep answering during a pending layout migration,
  # so the client does not lose an environment's workspaces and figures meanwhile.
  [[ "$cmd" == "ls" || "$cmd" == "stats" ]] && read_only=1
  if ! require_layout "$LAYOUT_VERSION"; then
    if (( read_only )); then
      log "WARNING: read-only command, continuing despite the layout message above"
    else
      exit "$LAYOUT_EXIT_CODE"
    fi
  fi
  case "$cmd" in
    up) cmd_up "$@" ;;
    down) cmd_down "$@" ;;
    ls) cmd_ls "$@" ;;
    stats) cmd_stats "$@" ;;
    *) die "unknown command: $cmd (up, down, ls, stats)" ;;
  esac
}

if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then main "$@"; fi
