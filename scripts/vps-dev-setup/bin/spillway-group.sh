#!/usr/bin/env bash
# spillway-group: organize projects into groups under the Spillway root.
#
#   spillway-group ls                              groups and their projects
#   spillway-group create <group>                    folder + .spillway-group marker
#   spillway-group move <project-ref> <group>      move a project into a group
#   spillway-group move <project-ref> --root       move it back to the root
#   options of move: --dry-run, --allow-dirty
#
# A group is a folder directly under the root holding a .spillway-group marker; one
# level only, and a group name must not be a project name at the root (and vice
# versa). move relocates the whole project folder and relinks what points at the old
# path: git worktrees (worktree repair), workspace state files (REPO=/WORKTREE=) with
# the project hook re-run for each live workspace, and the Claude Code history
# (~/.claude/projects folders + projects keys of ~/.claude.json).
#
# Run as spillway-agent. Guarded by LAYOUT_VERSION like the other layout tools.
set -euo pipefail

EDGE_NETWORK="${EDGE_NETWORK:-edge}"
LIMITS_FILE="${LIMITS_FILE:-/etc/spillway/environment.conf}"
STATE_DIR="${STATE_DIR:-$HOME/.local/state/spillway/workspaces}"

# --- Layout guard (see spillway-migrate) -------------------------------------
LAYOUT_VERSION=3
LAYOUT_VERSION_FILE="${LAYOUT_VERSION_FILE:-/etc/spillway/layout-version}"
MIGRATE_LOCK_FILE="${MIGRATE_LOCK_FILE:-/run/spillway/spillway-migrate.lock}"
LAYOUT_EXIT_CODE=3

# Handed to the project hook; same values as in bin/spillway-env.sh (a bats test compares them).
DEFAULT_CONTAINER_CPUS=1
DEFAULT_CONTAINER_MEMORY=512m
DEFAULT_CONTAINER_PIDS=256
ALLOWED_CAPABILITIES="CHOWN DAC_OVERRIDE FOWNER KILL NET_BIND_SERVICE SETGID SETUID"

log() { printf '[spillway-group] %s\n' "$*" >&2; }
die() { printf '[spillway-group] ERROR: %s\n' "$*" >&2; exit 1; }

# --- Pure helpers (unit-tested in tests/spillway-group.bats) ------------------

# conf_get <file> <key> -> value of the last KEY=value line ([A-Za-z0-9._/-]+), empty if none
conf_get() {
  sed -n "s/^$2=\\([A-Za-z0-9._/-][A-Za-z0-9._/-]*\\)$/\\1/p" "$1" 2>/dev/null | tail -n1
}

# env_name <limits-file> -> ENV_NAME from the file (a DNS label), empty otherwise
env_name() {
  local value
  value=$(conf_get "$1" ENV_NAME)
  [[ "$value" =~ ^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$ ]] || value=""
  printf '%s\n' "$value"
}

# container_limits <limits-file> -> "<cpus> <memory> <pids>" for each workspace container
# (same function and defaults as in bin/spillway-env.sh)
container_limits() {
  local cpus memory pids
  cpus=$(conf_get "$1" WORKSPACE_CONTAINER_CPUS)
  memory=$(conf_get "$1" WORKSPACE_CONTAINER_MEMORY)
  pids=$(conf_get "$1" WORKSPACE_CONTAINER_PIDS)
  [[ "$cpus" =~ ^[0-9]+(\.[0-9]+)?$ && "$cpus" =~ [1-9] ]] || cpus=$DEFAULT_CONTAINER_CPUS
  [[ "$memory" =~ ^[1-9][0-9]*[kmg]$ ]] || memory=$DEFAULT_CONTAINER_MEMORY
  [[ "$pids" =~ ^[1-9][0-9]*$ ]] || pids=$DEFAULT_CONTAINER_PIDS
  printf '%s %s %s\n' "$cpus" "$memory" "$pids"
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
  local root=$1 name=$2 d g
  shopt -s nullglob
  for d in "$root"/*/; do
    d=${d%/}
    [[ -d "$d/repo" && ! -f "$d/.spillway-group" && "$(basename "$d")" == "$name" ]] && printf '%s\n' "$d"
  done
  for d in "$root"/*/; do
    d=${d%/}
    [[ -f "$d/.spillway-group" ]] || continue
    for g in "$d"/*/; do
      g=${g%/}
      [[ -d "$g/repo" && "$(basename "$g")" == "$name" ]] && printf '%s\n' "$g"
    done
  done
  shopt -u nullglob
}

# resolve_project <root> <ref> -> project dir; <group>/<project> or a unique bare name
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

# ref_of <root> <project-dir> -> <project> or <group>/<project>
ref_of() {
  local root=$1 pdir=$2 parent
  parent=$(dirname "$pdir")
  if [[ -f "$parent/.spillway-group" ]]; then
    printf '%s/%s\n' "$(basename "$parent")" "$(basename "$pdir")"
  else
    printf '%s\n' "$(basename "$pdir")"
  fi
}

# valid_name <name> -> 0 for a project/group name ([A-Za-z0-9._-]+, no "..")
valid_name() {
  [[ "$1" =~ ^[A-Za-z0-9._-]+$ && "$1" != *..* ]]
}

# --- Side effects --------------------------------------------------------------

# cwd_inside <dir> -> 0 when a process has its working directory under <dir>
cwd_inside() {
  local p c
  for p in /proc/[0-9]*/cwd; do
    c=$(readlink "$p" 2>/dev/null) || continue
    [[ "$c" == "$1" || "$c" == "$1"/* ]] && return 0
  done
  return 1
}

# worktrees_of <repo> -> one worktree path per line (git worktree list --porcelain)
worktrees_of() {
  git -C "$1" worktree list --porcelain | sed -n 's/^worktree //p'
}

# dirty_worktrees <repo> -> one dirty worktree per line
dirty_worktrees() {
  local wt
  while IFS= read -r wt; do
    [[ -n "$(git -C "$wt" status --porcelain 2>/dev/null)" ]] && printf '%s\n' "$wt"
  done < <(worktrees_of "$1")
  return 0
}

# claude_json_backup: path of this run's backup of ~/.claude.json, unique per run
# (UTC time + PID), so a later run never overwrites an earlier backup.
CLAUDE_JSON_BACKUP=""
claude_json_backup() {
  printf '%s/.claude.json.bak-spillway-%s-%s\n' "$HOME" "$(date -u +%Y%m%dT%H%M%SZ)" "$$"
}

# rename_claude_history <old-prefix> <new-prefix>: ~/.claude/projects folders
# (encoded paths, matched by prefix) and the projects keys of ~/.claude.json
# (raw paths). The json file is backed up next to itself first.
rename_claude_history() {
  # Backup path chosen once per run (see claude_json_backup).
  [[ -n "$CLAUDE_JSON_BACKUP" ]] || CLAUDE_JSON_BACKUP=$(claude_json_backup)
  python3 - "$1" "$2" "$CLAUDE_JSON_BACKUP" <<'PY'
import json, os, re, shutil, sys, tempfile
old, new = sys.argv[1], sys.argv[2]
def enc(p): return re.sub(r'[^A-Za-z0-9]', '-', p)
eold, enew = enc(old), enc(new)
home = os.path.expanduser("~")
pd = os.path.join(home, ".claude", "projects")
if os.path.isdir(pd):
    for name in os.listdir(pd):
        if name == eold:
            target = enew
        elif name.startswith(eold + "-"):
            target = enew + name[len(eold):]
        else:
            continue
        dst = os.path.join(pd, target)
        if not os.path.exists(dst):
            os.rename(os.path.join(pd, name), dst)
cj = os.path.join(home, ".claude.json")
if os.path.isfile(cj):
    # One backup per run, taken before the first change and never overwritten by
    # the later calls of the same run, so it restores the state before the run.
    bak = sys.argv[3]
    if not os.path.exists(bak):
        shutil.copy2(cj, bak)
    with open(cj) as f:
        data = json.load(f)
    projects = data.get("projects", {})
    for key in list(projects.keys()):
        if key == old:
            nk = new
        elif key.startswith(old + "/"):
            nk = new + key[len(old):]
        else:
            continue
        if nk != key and nk not in projects:
            projects[nk] = projects.pop(key)
    # Atomic write: a temporary file in the same folder, then os.replace.
    fd, tmp = tempfile.mkstemp(dir=home, prefix=".claude.json.")
    try:
        with os.fdopen(fd, "w") as f:
            json.dump(data, f, indent=2)
        shutil.copymode(cj, tmp)
        os.replace(tmp, cj)
    except BaseException:
        os.unlink(tmp)
        raise
PY
}

# rerun_hook <state-file> <new-worktree> — re-run the project hook for a live workspace
rerun_hook() {
  local sf=$1 wt=$2 slug host cpus memory pids
  read -r cpus memory pids <<< "$(container_limits "$LIMITS_FILE")"
  slug=$(basename "$sf" .workspace)
  host=$(sed -n 's/^HOST=//p' "$sf")
  ( cd "$wt" && SPILLWAY_WORKSPACE_SLUG="$slug" SPILLWAY_WORKSPACE_NAME="ws-$slug" \
      SPILLWAY_WORKSPACE_HOST="$host" SPILLWAY_WORKSPACE_URL="https://$host" \
      SPILLWAY_ENV_NAME="$(env_name "$LIMITS_FILE")" \
      SPILLWAY_CONTAINER_CPUS="$cpus" SPILLWAY_CONTAINER_MEMORY="$memory" \
      SPILLWAY_CONTAINER_PIDS="$pids" SPILLWAY_CONTAINER_CAPABILITIES="$ALLOWED_CAPABILITIES" \
      SPILLWAY_EDGE_NETWORK="$EDGE_NETWORK" ./.spillway/workspace.sh up ) \
    || log "hook re-run failed for $slug (it may need 'spillway-env workspace up' by hand)"
}

# --- Commands ----------------------------------------------------------------

cmd_ls() {
  local root d g
  root=$(spillway_root) || die "invalid SPILLWAY_ROOT: must be an absolute path without '..'"
  shopt -s nullglob
  printf 'projects at the root:\n'
  for d in "$root"/*/; do
    d=${d%/}
    [[ -d "$d/repo" && ! -f "$d/.spillway-group" ]] && printf '  %s\n' "$(basename "$d")"
  done
  for d in "$root"/*/; do
    d=${d%/}
    [[ -f "$d/.spillway-group" ]] || continue
    printf 'group %s:\n' "$(basename "$d")"
    for g in "$d"/*/; do
      g=${g%/}
      [[ -d "$g/repo" ]] && printf '  %s/%s\n' "$(basename "$d")" "$(basename "$g")"
    done
  done
  shopt -u nullglob
}

cmd_create() {
  local root group=$1
  root=$(spillway_root) || die "invalid SPILLWAY_ROOT: must be an absolute path without '..'"
  valid_name "$group" || die "invalid group name: $group"
  [[ "$group" != */* ]] || die "no nesting: a group lives directly under the root"
  [[ ! -d "$root/$group/repo" ]] || die "'$group' is already a project at the root"
  if [[ -f "$root/$group/.spillway-group" ]]; then
    log "group $group already exists"
    return 0
  fi
  install -d -m 700 "$root/$group"
  touch "$root/$group/.spillway-group"
  log "created group $group"
}

cmd_move() {
  local ref=$1 dest=$2 dry_run=0 allow_dirty=0
  shift 2
  while [[ $# -gt 0 ]]; do
    case "$1" in
      --dry-run) dry_run=1; shift ;;
      --allow-dirty) allow_dirty=1; shift ;;
      *) die "unexpected argument: $1" ;;
    esac
  done
  local root src dst group project
  root=$(spillway_root) || die "invalid SPILLWAY_ROOT: must be an absolute path without '..'"
  src=$(resolve_project "$root" "$ref") || die "unknown project: $ref"
  project=$(basename "$src")
  if [[ "$dest" == "--root" ]]; then
    group=""
  else
    valid_name "$dest" || die "invalid group name: $dest"
    [[ "$dest" != */* ]] || die "no nesting: a group lives directly under the root"
    [[ ! -d "$root/$dest/repo" ]] || die "'$dest' is already a project at the root"
    group=$dest
  fi
  [[ "$src" != "$(project_dir "$root" "$group" "$project")" ]] || { log "already there"; return 0; }
  dst=$(project_dir "$root" "$group" "$project")
  if [[ -d "$dst/repo/.git" ]]; then
    local old_remote
    old_remote=$(git -C "$dst/repo" remote get-url origin 2>/dev/null || true)
    local src_remote
    src_remote=$(git -C "$src/repo" remote get-url origin 2>/dev/null || true)
    [[ "$old_remote" == "$src_remote" ]] || die "$dst already exists with a different origin ($old_remote)"
    log "$dst already exists with the same origin; nothing to do"
    return 0
  fi

  # Preconditions (same as migration 0002).
  if cwd_inside "$src"; then
    die "a process has its working directory inside $src; close it first"
  fi
  if (( ! allow_dirty )); then
    local dirty
    dirty=$(dirty_worktrees "$src/repo" || true)
    [[ -z "$dirty" ]] || die "dirty worktree(s): $(echo "$dirty" | tr '\n' ' ')(commit, stash, or --allow-dirty)"
  fi

  local wt newwt
  if (( dry_run )); then
    printf 'mv %s %s\n' "$src" "$dst"
    while IFS= read -r wt; do
      newwt=${wt/#$src/$dst}
      [[ "$newwt" != "$wt" ]] && printf 'repair %s\n' "$newwt"
    done < <(worktrees_of "$src/repo")
    local sf
    shopt -s nullglob
    for sf in "$STATE_DIR"/*.workspace; do
      [[ "$(sed -n 's/^REPO=//p' "$sf")" == "$src/repo" ]] || continue
      printf 'rewrite %s\n' "$sf"
      printf 'restart %s\n' "$(basename "$sf" .workspace)"
    done
    shopt -u nullglob
    printf 'rename-claude-history %s %s\n' "$src/repo" "$dst/repo"
    return 0
  fi

  log "moving $(ref_of "$root" "$src") -> $(ref_of "$root" "$dst")"
  install -d -m 700 "$(dirname "$dst")"
  if [[ -n "$group" && ! -f "$root/$group/.spillway-group" ]]; then
    install -d -m 700 "$root/$group"; touch "$root/$group/.spillway-group"
  fi
  mv "$src" "$dst"
  printf 'mv %s %s\n' "$src" "$dst"

  # git worktree metadata still points at the old paths
  local repairs=()
  while IFS= read -r wt; do
    newwt=${wt/#$src/$dst}
    [[ "$newwt" != "$wt" ]] && repairs+=("$newwt")
  done < <(git -C "$dst/repo" worktree list --porcelain | sed -n 's/^worktree //p')
  if (( ${#repairs[@]} )); then
    git -C "$dst/repo" worktree repair "${repairs[@]}"
    printf 'repair %s\n' "${repairs[@]}"
  fi
  git -C "$dst/repo" worktree prune

  # workspace state files: rewrite REPO=/WORKTREE=, re-run the hook for live workspaces
  local sf slug old_wt
  shopt -s nullglob
  for sf in "$STATE_DIR"/*.workspace; do
    [[ "$(sed -n 's/^REPO=//p' "$sf")" == "$src/repo" ]] || continue
    slug=$(basename "$sf" .workspace)
    old_wt=$(sed -n 's/^WORKTREE=//p' "$sf")
    newwt=${old_wt/#$src/$dst}
    sed -i "s|^REPO=.*|REPO=$dst/repo|; s|^WORKTREE=.*|WORKTREE=$newwt|" "$sf"
    printf 'rewrite %s\n' "$sf"
    if [[ -d "$newwt" ]]; then
      printf 'restart %s\n' "$slug"
      rerun_hook "$sf" "$newwt"
    fi
  done
  shopt -u nullglob

  rename_claude_history "$src/repo" "$dst/repo"
  printf 'rename-claude-history %s %s\n' "$src/repo" "$dst/repo"
  log "done: $(ref_of "$root" "$dst")"
}

# --- Layout guard (duplicated in each guarded bin/ script) --------------------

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
    printf '[spillway-group] layout check: migration in progress (%s held)\n' "$MIGRATE_LOCK_FILE" >&2
    return "$LAYOUT_EXIT_CODE"
  fi
  current=$(cat "$LAYOUT_VERSION_FILE" 2>/dev/null || true)
  cmp=$(compare_layout "$current" "$expected")
  case "$cmp" in
    equal) return 0 ;;
    lower)   printf "[spillway-group] layout v%s, these tools expect v%s: the operator must run 'spillway-migrate apply'\n" "$current" "$expected" >&2 ;;
    higher)  printf '[spillway-group] layout v%s is newer than these tools (v%s): the operator must run spillway-update\n' "$current" "$expected" >&2 ;;
    unknown) printf '[spillway-group] layout version unknown: the operator must run spillway-update\n' >&2 ;;
  esac
  return "$LAYOUT_EXIT_CODE"
}

main() {
  [[ $EUID -ne 0 ]] || die "run as the agent user, not root"
  local cmd=${1:-}; shift || true
  local read_only=0
  [[ "$cmd" == "ls" ]] && read_only=1
  if ! require_layout "$LAYOUT_VERSION"; then
    if (( read_only )); then
      log "WARNING: read-only command, continuing despite the layout message above"
    else
      exit "$LAYOUT_EXIT_CODE"
    fi
  fi
  case "$cmd" in
    ls) cmd_ls ;;
    create) [[ $# -eq 1 ]] || die "usage: spillway-group create <group>"; cmd_create "$1" ;;
    move) [[ $# -ge 2 ]] || die "usage: spillway-group move <project-ref> <group|--root> [--dry-run] [--allow-dirty]"; cmd_move "$@" ;;
    -h|--help|help|"") sed -n '2,15p' "$0" | sed 's/^# \{0,1\}//' ;;
    *) die "unknown command: $cmd (ls, create, move)" ;;
  esac
}

if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then main "$@"; fi
