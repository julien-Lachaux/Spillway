#!/usr/bin/env bash
# run-as: root
# requires: runuser sed grep
# 0004-spillway-prefix: layout v3 -> v4. Every setting of Spillway is named SPILLWAY_<NAME>
# (operator's decision, 2026-12-22). Renames the keys in the settings files, nothing else:
#
#   root part    /etc/spillway/environment.conf
#   agent part   ~/.config/spillway/environment.conf, ~/.config/runq/config and
#                ~/runq/projects/*/project.conf (a runner), always as the agent: this file
#                starts itself again through runuser, root never writes in the agent's home
#
# When a file holds both names, the new one already wins: the former line is removed. Values,
# comments, order and every other key stay as they are. Each changed file is replaced atomically,
# with its mode, after a copy next to it (<file>.bak-spillway-<date>-<pid>).
#
# check refuses a file that mentions a former name and has a line it does not understand, and an
# installed runq-remote or runq too old to read the new names. A file that mentions no former
# name is left alone, whatever it holds.
#
# On a machine without spillway-migrate (operator's workstation, runner), its account can run the
# agent part alone: bash 0004-spillway-prefix.sh agent-check, agent-plan, then agent-apply.
#
# Frozen and self-contained: never edit once released (fix forward), and never call
# the current bin/ scripts (they change). Duplication is accepted.
set -euo pipefail

SPILLWAY_ETC="${SPILLWAY_ETC:-/etc/spillway}"

# Former names, per kind of file.
ENV_KEYS=(ENV_NAME DEV_DOMAIN MAX_WORKSPACES MAX_WORKSPACES_CEILING MAX_RUNS MAX_RUNS_CEILING
  AUTO_UPDATE WORKSPACE_CONTAINER_CPUS WORKSPACE_CONTAINER_MEMORY WORKSPACE_CONTAINER_PIDS
  EDGE_NETWORK RUNQ_RUNNER_HOST RUNQ_RUNNER_USER RUNQ_RUNNER_HOSTKEY)
CLIENT_KEYS=(RUNQ_HOST RUNQ_PROJECT RUNQ_SSH RUNQ_BASE)
PROJECT_KEYS=(RUNQ_BASE_REF)

die() { printf 'ERROR: %s\n' "$*" >&2; exit 1; }

# ================================ One settings file ================================

# select_file <file>: sets PREFIX (what may precede a key), LINE (a line that sets one) and KEYS.
# environment.conf is parsed by the tools: KEY=value, any value. The runq files are read by bash:
# one assignment of one word per line, so that nothing else can hide on it.
select_file() {
  local word="([^[:space:]\"'\\\\;&|<>()\`#]|\\\\.|\"([^\"\\\\]|\\\\.)*\"|'[^']*')"
  case "$1" in
    */environment.conf) PREFIX=''; KEYS=("${ENV_KEYS[@]}"); LINE='^[A-Za-z_][A-Za-z0-9_]*=' ;;
    */project.conf) KEYS=("${PROJECT_KEYS[@]}") ;;
    *) KEYS=("${CLIENT_KEYS[@]}") ;;
  esac
  [[ "$1" != */environment.conf ]] || return 0
  PREFIX='[[:space:]]*(export[[:space:]]+)?'
  LINE="^${PREFIX}[A-Za-z_][A-Za-z0-9_]*=$word*([[:space:]]+#.*|[[:space:]]*)\$"
}

has_key() { grep -qE "^$PREFIX$2=" "$1"; }

# check_file <file> -> 0 when it can be migrated or has nothing to migrate; else 1 and the reason
# on stderr, without the content of the line
check_file() {
  local file=$1 names line n=0 bad=0
  [[ -e "$file" ]] || return 0
  [[ -f "$file" && -r "$file" ]] || { printf '%s: not a readable file\n' "$file" >&2; return 1; }
  select_file "$file"
  names=$(IFS='|'; printf '%s' "${KEYS[*]}")
  { grep -vE '^[[:space:]]*#' "$file" || true; } | grep -wE "$names" >/dev/null || return 0
  while IFS= read -r line || [[ -n "$line" ]]; do
    n=$((n + 1))
    [[ ! "$line" =~ ^[[:space:]]*(#|$) ]] || continue
    if [[ ! "$line" =~ $LINE ]]; then
      printf '%s:%s: not a KEY=value line, fix or remove it first\n' "$file" "$n" >&2; bad=1
    elif [[ -n "$PREFIX" && "$line" =~ \$\{?($names)([^A-Za-z0-9_]|$) ]]; then
      printf '%s:%s: a value uses the former name %s, change it by hand first\n' "$file" "$n" "${BASH_REMATCH[1]}" >&2; bad=1
    fi
  done < "$file"
  return "$bad"
}

# file_actions <file> -> one line per key still to rename or remove
file_actions() {
  local k
  [[ -f "$1" ]] || return 0
  select_file "$1"
  for k in "${KEYS[@]}"; do
    has_key "$1" "$k" || continue
    if has_key "$1" "SPILLWAY_$k"; then printf 'remove-key %s %s (SPILLWAY_%s is set)\n' "$k" "$1" "$k"
    else printf 'rename-key %s SPILLWAY_%s %s\n' "$k" "$k" "$1"; fi
  done
}

migrate_file() { # <file>
  local actions real backup tmp k script=()
  actions=$(file_actions "$1")
  [[ -n "$actions" ]] || return 0
  select_file "$1"
  for k in "${KEYS[@]}"; do
    if has_key "$1" "SPILLWAY_$k"; then script+=(-e "/^$PREFIX$k=/d")
    else script+=(-e "s/^($PREFIX)$k=/\\1SPILLWAY_$k=/"); fi
  done
  real=$(readlink -f "$1")   # a file kept elsewhere stays a link
  backup="$real.bak-spillway-$(date -u +%Y%m%dT%H%M%SZ)-$$"
  cp -p "$real" "$backup"
  printf 'backup %s\n' "$backup"
  tmp=$(mktemp "$real.tmp.XXXXXX")
  if ! { sed -E "${script[@]}" "$real" > "$tmp" && chmod --reference="$real" "$tmp" \
      && { [[ $EUID -ne 0 ]] || chown --reference="$real" "$tmp"; } && mv -f "$tmp" "$real"; }; then
    rm -f "$tmp"
    die "could not rewrite $1, it is unchanged"
  fi
  printf '%s\n' "$actions"
}

# ==================================== Root part ====================================

# as_agent <subcommand>: this file again, as the agent user with a clean environment. fd 9 is
# spillway-migrate's lock: closed here.
as_agent() {
  local user="${SPILLWAY_AGENT_USER:-spillway-agent}" home="${SPILLWAY_AGENT_HOME:-}" self
  [[ -n "$home" ]] || home=$(getent passwd "$user" | cut -d: -f6 || true)
  [[ "$home" == /* ]] || die "cannot find the home of the agent user '$user'"
  self=$(readlink -f "${BASH_SOURCE[0]}")
  ( cd "$home" && runuser -u "$user" -- env -i HOME="$home" \
      PATH="${SPILLWAY_AGENT_PATH:-/usr/local/bin:/usr/bin:/bin}" bash "$self" "$1" </dev/null 9>&- )
}

# ==================================== Agent part ===================================

agent_setup() {
  [[ $EUID -ne 0 ]] || die "the agent part never runs as root"
  CLIENT_CONF="$HOME/.config/runq/config"
  shopt -s nullglob
  PROJECT_CONFS=("$HOME"/runq/projects/*/project.conf)
  AGENT_FILES=("$HOME/.config/spillway/environment.conf" "$CLIENT_CONF" "${PROJECT_CONFS[@]}")
}

# too_old <program> <new-name> -> 0 when it is installed and does not know the new name
too_old() { [[ -e "$1" ]] && ! grep -q "$2" "$1"; }

agent_check() {
  local f bad=0
  for f in "${AGENT_FILES[@]}"; do check_file "$f" || bad=1; done
  # Copies that no update replaces: with a renamed file, an old one would lose its settings.
  if [[ -n "$(file_actions "$CLIENT_CONF")" ]] && too_old "$HOME/.local/bin/runq-remote" SPILLWAY_RUNQ_HOST; then
    printf '%s is too old for the new names. First, as %s: install -m 755 /usr/local/lib/spillway/runq/client/runq-remote %s\n' \
      "$HOME/.local/bin/runq-remote" "$(id -un)" "$HOME/.local/bin/runq-remote" >&2
    bad=1
  fi
  for f in "${PROJECT_CONFS[@]}"; do
    [[ -n "$(file_actions "$f")" ]] || continue
    too_old "$HOME/runq/bin/runq" SPILLWAY_RUNQ_BASE_REF || break
    printf '%s is too old for the new names: first install runq, runq-gate and spillway-settings in %s (README, "Run queue")\n' \
      "$HOME/runq/bin/runq" "$HOME/runq/bin" >&2
    bad=1
    break
  done
  return "$bad"
}

agent_plan() {
  local f names
  for f in "${AGENT_FILES[@]}"; do file_actions "$f"; done
  # Shell code, not settings files: named, never edited.
  names=$(IFS='|'; printf '%s' "${ENV_KEYS[*]}|${CLIENT_KEYS[*]}|${PROJECT_KEYS[*]}|RUNQ_[A-Z_]+")
  for f in "$HOME/.bashrc" "$HOME/.profile" "$HOME/runq/env.sh"; do
    if [[ -f "$f" ]] && grep -qE "^([^#]*[^#A-Za-z0-9_])?($names)=" "$f"; then
      printf 'note: %s sets former names, add the SPILLWAY_ prefix by hand\n' "$f"
    fi
  done
}

agent_apply() {
  local f
  for f in "${AGENT_FILES[@]}"; do migrate_file "$f"; done
}

main() {
  local conf="$SPILLWAY_ETC/environment.conf"
  case "${1:-}" in
    plan)
      file_actions "$conf"
      as_agent agent-plan ;;
    check)
      check_file "$conf" || die "preconditions failed"
      as_agent agent-check || die "preconditions failed" ;;
    apply)
      check_file "$conf" || die "preconditions failed"
      as_agent agent-check || die "preconditions failed"
      migrate_file "$conf"
      as_agent agent-apply ;;
    agent-plan) agent_setup; agent_plan ;;
    agent-check) agent_setup; agent_check ;;
    agent-apply) agent_setup; agent_check || die "preconditions failed"; agent_apply ;;
    *) echo "usage: $0 plan|check|apply" >&2; exit 2 ;;
  esac
}

main "$@"
