#!/usr/bin/env bash
# run-as: agent
# requires: git python3 find sed
# 0002-project-folders: layout v1 -> v2. One working folder per project under the
# Spillway root (default ~/spillway): every clone ~/repos/<forge>/<owner>/<project>
# becomes <root>/<project>/repo, and its worktrees ~/worktrees/<project>/<slug>
# become <root>/<project>/worktrees/<slug>. Env state files are rewritten and the
# project hook is re-run for each live environment; the Claude Code history is
# renamed. Restarting a live environment runs the project's own `.spillway/env.sh up`
# hook (code from the project's repository) as the agent user: plan says so.
# ~/briefs is NOT moved (the migration cannot know which project it belongs
# to): a line about it is printed when it exists.
#
# Frozen and self-contained: never edit once released (fix forward), and never call
# the current bin/ scripts (they change). Duplication is accepted.
set -euo pipefail

CONF_FILE="${LIMITS_FILE:-/etc/spillway/environment.conf}"
STATE_DIR="$HOME/.local/state/spillway/envs"

conf_get() {
  sed -n "s/^$2=\\([A-Za-z0-9._/-][A-Za-z0-9._/-]*\\)$/\\1/p" "$1" 2>/dev/null | tail -n1
}

# spillway-migrate runs this under `env -i`: the edge network comes from the conf
# file, like SPILLWAY_ROOT, with the same default as the bin/ scripts.
EDGE_NETWORK="${EDGE_NETWORK:-$(conf_get "$CONF_FILE" EDGE_NETWORK || true)}"
EDGE_NETWORK="${EDGE_NETWORK:-edge}"

spillway_root() {
  local root="${SPILLWAY_ROOT:-}"
  [[ -n "$root" ]] || root=$(conf_get "$CONF_FILE" SPILLWAY_ROOT)
  root="${root:-$HOME/spillway}"
  case "$root" in /*) ;; *) printf 'invalid SPILLWAY_ROOT (not absolute): %s\n' "$root" >&2; return 1 ;; esac
  if [[ "$root" == *".."* ]]; then printf 'invalid SPILLWAY_ROOT (contains ..): %s\n' "$root" >&2; return 1; fi
  printf '%s\n' "$root"
}

# clones -> one clone dir per line (dirs under ~/repos that contain a .git)
clones() {
  [[ -d "$HOME/repos" ]] || return 0
  find "$HOME/repos" -name .git -type d -prune 2>/dev/null | sed 's|/\.git$||'
}

# worktrees_of <repo> -> one worktree path per line
worktrees_of() {
  git -C "$1" worktree list --porcelain | sed -n 's/^worktree //p'
}

# cwd_under <dir> -> 0 when a process has its working directory under <dir>
cwd_under() {
  local p c
  for p in /proc/[0-9]*/cwd; do
    c=$(readlink "$p" 2>/dev/null) || continue
    [[ "$c" == "$1" || "$c" == "$1"/* ]] && return 0
  done
  return 1
}

# claude_json_backup: path of this run's backup of ~/.claude.json, unique per run
# (UTC time + PID), so a later run never overwrites an earlier backup.
CLAUDE_JSON_BACKUP=""
claude_json_backup() {
  printf '%s/.claude.json.bak-spillway-%s-%s\n' "$HOME" "$(date -u +%Y%m%dT%H%M%SZ)" "$$"
}

# rename_claude_history <old-prefix> <new-prefix> (see bin/spillway-group.sh)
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

RESTARTS=0 # number of environments plan_clone announces a restart for

plan_clone() { # <clone> <root>
  local clone=$1 root=$2 project newp wt newwt sf
  project=$(basename "$clone")
  newp=$(project_dir_path "$root" "$project")
  printf 'mv %s %s\n' "$clone" "$newp/repo"
  while IFS= read -r wt; do
    [[ "$wt" == "$clone" ]] && continue
    case "$wt" in
      "$HOME/worktrees/$project"/*)
        newwt="$newp/worktrees/${wt##*/}"
        printf 'mv %s %s\n' "$wt" "$newwt"
        printf 'repair %s\n' "$newwt"
        ;;
    esac
  done < <(worktrees_of "$clone")
  shopt -s nullglob
  for sf in "$STATE_DIR"/*.env; do
    [[ "$(sed -n 's/^REPO=//p' "$sf")" == "$clone" ]] || continue
    printf 'rewrite %s\n' "$sf"
    printf 'restart %s\n' "$(basename "$sf" .env)"
    RESTARTS=$((RESTARTS + 1))
  done
  shopt -u nullglob
  printf 'rename-claude-history %s %s\n' "$clone" "$newp/repo"
  printf 'mkdir %s/worktrees %s/briefs\n' "$newp" "$newp"
}

project_dir_path() { printf '%s/%s\n' "$1" "$2"; }

check_all() { # <root>
  local root=$1 clone project dups wt c
  # the commands of the "# requires:" header (spillway-migrate checks them too)
  for c in git python3 find sed; do
    command -v "$c" >/dev/null || { printf 'missing command: %s\n' "$c" >&2; return 1; }
  done
  if cwd_under "$HOME/repos" || cwd_under "$HOME/worktrees"; then
    printf 'a process has its working directory under ~/repos or ~/worktrees; close it first\n' >&2
    return 1
  fi
  # every worktree clean
  while IFS= read -r clone; do
    while IFS= read -r wt; do
      if [[ -n "$(git -C "$wt" status --porcelain 2>/dev/null)" ]]; then
        printf 'dirty worktree: %s (commit, stash or remove it first)\n' "$wt" >&2
        return 1
      fi
    done < <(worktrees_of "$clone")
  done < <(clones)
  # no two clones share a project name
  dups=$(clones | while IFS= read -r c; do basename "$c"; done | sort | uniq -d)
  if [[ -n "$dups" ]]; then
    printf 'several clones share a project name, cannot choose: %s\n' "$(echo "$dups" | tr '\n' ' ')" >&2
    return 1
  fi
  # no <root>/<project> yet with a different origin
  while IFS= read -r clone; do
    project=$(basename "$clone")
    local newrepo="$root/$project/repo" old_remote new_remote
    if [[ -d "$newrepo/.git" ]]; then
      old_remote=$(git -C "$clone" remote get-url origin 2>/dev/null || true)
      new_remote=$(git -C "$newrepo" remote get-url origin 2>/dev/null || true)
      if [[ "$old_remote" != "$new_remote" ]]; then
        printf '%s already exists with a different origin (%s)\n' "$newrepo" "$new_remote" >&2
        return 1
      fi
    fi
  done < <(clones)
  return 0
}

apply_clone() { # <clone> <root>
  local clone=$1 root=$2 project newp wt newwt repairs=() sf slug old_wt host
  project=$(basename "$clone")
  newp="$root/$project"
  printf 'mv %s %s\n' "$clone" "$newp/repo"
  install -d -m 700 "$newp"
  mv "$clone" "$newp/repo"
  # worktrees: list before the move, relocate the ones under ~/worktrees/<project>/
  local wts
  mapfile -t wts < <(worktrees_of "$newp/repo")
  for wt in "${wts[@]}"; do
    [[ "$wt" == "$newp/repo" ]] && continue
    case "$wt" in
      "$HOME/worktrees/$project"/*)
        newwt="$newp/worktrees/${wt##*/}"
        printf 'mv %s %s\n' "$wt" "$newwt"
        install -d -m 700 "$newp/worktrees"
        mv "$wt" "$newwt"
        repairs+=("$newwt")
        ;;
    esac
  done
  if (( ${#repairs[@]} )); then
    git -C "$newp/repo" worktree repair "${repairs[@]}"
    printf 'repair %s\n' "${repairs[@]}"
  fi
  git -C "$newp/repo" worktree prune
  # env state files of this project: rewrite REPO=/WORKTREE=, re-run the hook
  shopt -s nullglob
  for sf in "$STATE_DIR"/*.env; do
    [[ "$(sed -n 's/^REPO=//p' "$sf")" == "$clone" ]] || continue
    slug=$(basename "$sf" .env)
    old_wt=$(sed -n 's/^WORKTREE=//p' "$sf")
    newwt="$newp/worktrees/${old_wt##*/}"
    host=$(sed -n 's/^HOST=//p' "$sf")
    sed -i "s|^REPO=.*|REPO=$newp/repo|; s|^WORKTREE=.*|WORKTREE=$newwt|" "$sf"
    printf 'rewrite %s\n' "$sf"
    if [[ -d "$newwt" && -x "$newwt/.spillway/env.sh" ]]; then
      printf 'restart %s\n' "$slug"
      ( cd "$newwt" && SPILLWAY_ENV_SLUG="$slug" SPILLWAY_ENV_NAME="env-$slug" \
          SPILLWAY_ENV_HOST="$host" SPILLWAY_ENV_URL="https://$host" \
          SPILLWAY_EDGE_NETWORK="$EDGE_NETWORK" ./.spillway/env.sh up ) \
        || printf 'hook re-run failed for %s\n' "$slug" >&2
    fi
  done
  shopt -u nullglob
  rename_claude_history "$clone" "$newp/repo"
  rename_claude_history "$HOME/worktrees/$project" "$newp/worktrees"
  printf 'rename-claude-history %s %s\n' "$clone" "$newp/repo"
  install -d -m 700 "$newp/worktrees" "$newp/briefs"
  printf 'mkdir %s/worktrees %s/briefs\n' "$newp" "$newp"
}

main() {
  local sub=${1:-}; shift || true
  local root
  root=$(spillway_root) || exit 1
  case "$sub" in
    plan)
      while IFS= read -r clone; do
        plan_clone "$clone" "$root"
      done < <(clones)
      if (( RESTARTS )); then
        printf '%s\n' "warning: $RESTARTS live environment(s) whose worktree moves will be restarted (the 'restart' lines above): for each, the project's own .spillway/env.sh up hook (code from the project's repository, not from Spillway) runs as $(id -un)"
      else
        printf 'note: no live environment to restart, no project hook will run\n'
      fi
      if [[ -d "$HOME/briefs" ]]; then
        printf 'note: %s/briefs exists and is NOT moved; move it by hand into a project\n' "$HOME"
      fi
      ;;
    check)
      check_all "$root" || { printf 'preconditions failed\n' >&2; exit 1; }
      ;;
    apply)
      check_all "$root" || { printf 'preconditions failed\n' >&2; exit 1; }
      while IFS= read -r clone; do
        apply_clone "$clone" "$root"
      done < <(clones)
      # remove ~/repos and ~/worktrees once empty
      [[ -d "$HOME/repos" ]] && find "$HOME/repos" -depth -type d -empty -delete 2>/dev/null || true
      [[ -d "$HOME/worktrees" ]] && find "$HOME/worktrees" -depth -type d -empty -delete 2>/dev/null || true
      if [[ -d "$HOME/briefs" ]]; then
        printf 'note: %s/briefs exists and was NOT moved; move it by hand into a project\n' "$HOME"
      fi
      ;;
    *) echo "usage: $0 plan|check|apply" >&2; exit 2 ;;
  esac
}

main "$@"
