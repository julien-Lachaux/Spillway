#!/usr/bin/env bash
# run-as: root
# requires: runuser podman sed grep xargs cmp
# 0003-workspaces: layout v2 -> v3. What a branch runs on is now a "workspace", and
# spillway-env is the CLI of the environment (the machine).
#
# Root part, in /etc/spillway: modes (755, environment.conf 644, root password marker 600),
# MAX_ENVS renamed to MAX_WORKSPACES, missing keys added to environment.conf. ENV_NAME,
# DEV_DOMAIN and SPILLWAY_OPERATOR are asked on the terminal when the file lacks them,
# never guessed; the other missing keys get their default value.
#
# Agent part, in the agent's home and always run as the agent (this file starts itself
# again through runuser, root never writes there): for each live workspace, containers
# env-<slug>-... are removed with their volumes (databases are disposable), the state file
# envs/<slug>.env becomes workspaces/<slug>.workspace, the project's own
# .spillway/workspace.sh up hook (code from the project's repository) starts it again as
# ws-<slug>-..., with its route ws-<slug>.yml. Then the exports that moved to
# environment.conf leave ~/.bashrc, and the old skill is removed. Worktrees and branches
# are not touched.
#
# Each project renames its hook .spillway/env.sh to .spillway/workspace.sh first, in its own
# repository: check refuses while a live workspace has no .spillway/workspace.sh.
#
# Both parts live in one migration so that v3 is recorded only when both are done. Every
# step is skipped when already done: after an interruption, run it again.
#
# Frozen and self-contained: never edit once released (fix forward), and never call
# the current bin/ scripts (they change). Duplication is accepted.
set -euo pipefail

SPILLWAY_ETC="${SPILLWAY_ETC:-/etc/spillway}"
CONF_FILE="$SPILLWAY_ETC/environment.conf"
MARKER="$SPILLWAY_ETC/root-password-rotated"

die() { printf 'ERROR: %s\n' "$*" >&2; exit 1; }

# conf_raw <key> -> value of the last KEY=value line, whatever it holds
conf_raw() { { sed -n "s/^$1=//p" "$CONF_FILE" 2>/dev/null || true; } | tail -n1; }
conf_has() { grep -q "^$1=" "$CONF_FILE" 2>/dev/null; }

# valid_value <key> <value>
valid_value() {
  local label='[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?'
  case "$1" in
    ENV_NAME) [[ "$2" =~ ^$label$ ]] ;;
    DEV_DOMAIN) [[ "$2" =~ ^$label(\.$label)+$ ]] ;;
    SPILLWAY_OPERATOR) [[ "$2" =~ ^[^\<\>\"[:cntrl:]]+$ ]] ;;
    AUTO_UPDATE) [[ "$2" =~ ^(off|patch|minor)$ ]] ;;
    *) [[ "$2" =~ ^[0-9]+$ ]] ;;
  esac
}

# ============================ Root part: /etc/spillway =============================

ASKED_KEYS=(ENV_NAME DEV_DOMAIN SPILLWAY_OPERATOR)
DEFAULT_KEYS=(MAX_WORKSPACES MAX_WORKSPACES_CEILING AUTO_UPDATE MAX_RUNS MAX_RUNS_CEILING)
declare -A VALUES=()

# limit_now -> MAX_WORKSPACES the migrated file will hold
limit_now() {
  local v
  v=$(conf_raw MAX_WORKSPACES)
  [[ -n "$v" ]] || v=$(conf_raw MAX_ENVS)
  printf '%s\n' "${v:-4}"
}

default_value() { # <key>
  local limit
  case "$1" in
    MAX_WORKSPACES) limit_now ;;
    # never below the limit already in use
    MAX_WORKSPACES_CEILING) limit=$((10#$(limit_now))); printf '%s\n' "$(( limit > 4 ? limit : 4 ))" ;;
    AUTO_UPDATE) printf 'patch\n' ;;
    MAX_RUNS) printf '1\n' ;;
    MAX_RUNS_CEILING) printf '4\n' ;;
  esac
}

mode_is() { [[ "$(stat -c %a "$1")" == "$2" ]] && { [[ $EUID -ne 0 ]] || [[ "$(stat -c %u:%g "$1")" == 0:0 ]]; }; }

set_mode() { # <path> <mode>
  if [[ $EUID -eq 0 ]]; then chown root:root "$1"; fi
  chmod "$2" "$1"
}

# root_actions -> one line per change still to make in /etc/spillway
root_actions() {
  local k
  if ! mode_is "$SPILLWAY_ETC" 755; then printf 'chmod 755 %s\n' "$SPILLWAY_ETC"; fi
  if [[ -e "$MARKER" ]] && ! mode_is "$MARKER" 600; then printf 'chmod 600 %s\n' "$MARKER"; fi
  if [[ ! -e "$CONF_FILE" ]]; then
    printf 'create %s\n' "$CONF_FILE"
  elif ! mode_is "$CONF_FILE" 644; then
    printf 'chmod 644 %s\n' "$CONF_FILE"
  fi
  if conf_has MAX_ENVS; then
    if conf_has MAX_WORKSPACES; then printf 'remove-key MAX_ENVS %s\n' "$CONF_FILE"
    else printf 'rename-key MAX_ENVS MAX_WORKSPACES %s\n' "$CONF_FILE"; fi
  fi
  for k in "${ASKED_KEYS[@]}"; do
    conf_has "$k" || printf 'add-key %s %s (value asked to the operator)\n' "$k" "$CONF_FILE"
  done
  for k in "${DEFAULT_KEYS[@]}"; do
    conf_has "$k" && continue
    [[ "$k" == MAX_WORKSPACES ]] && conf_has MAX_ENVS && continue
    printf 'add-key %s=%s %s\n' "$k" "$(default_value "$k")" "$CONF_FILE"
  done
}

root_check() {
  local k bad=0
  [[ -d "$SPILLWAY_ETC" ]] || { printf '%s is missing\n' "$SPILLWAY_ETC" >&2; return 1; }
  for k in "${ASKED_KEYS[@]}" "${DEFAULT_KEYS[@]}" MAX_ENVS; do
    conf_has "$k" || continue
    valid_value "$k" "$(conf_raw "$k")" && continue
    printf '%s: invalid value for %s, fix or remove the line first (no quotes)\n' "$CONF_FILE" "$k" >&2
    bad=1
  done
  return "$bad"
}

# ask <key> <what>: read a valid value from the terminal into VALUES
ask() {
  local value
  while :; do
    printf '%s, %s: ' "$1" "$2" >&2
    IFS= read -r value || die "no value given for $1; $CONF_FILE is unchanged"
    value="${value#"${value%%[![:space:]]*}"}"; value="${value%"${value##*[![:space:]]}"}"
    if valid_value "$1" "$value"; then VALUES[$1]=$value; return 0; fi
    printf 'invalid value for %s\n' "$1" >&2
  done
}

new_conf() { # content of the migrated file
  local k
  if [[ -e "$CONF_FILE" ]]; then
    if conf_has MAX_WORKSPACES; then sed '/^MAX_ENVS=/d' "$CONF_FILE"
    else sed 's/^MAX_ENVS=/MAX_WORKSPACES=/' "$CONF_FILE"; fi | sed -e '$a\' # ends with a newline
  else
    printf '%s\n' '# Settings of this Spillway environment (the machine), read by spillway-env.' \
      '# Owned by root so agents can read it but not raise their own limits: edit it as root.' \
      '# One KEY=value per line, no quotes. No secret here: the file is world-readable.'
  fi
  for k in "${ASKED_KEYS[@]}"; do
    if ! conf_has "$k"; then printf '%s=%s\n' "$k" "${VALUES[$k]}"; fi
  done
  for k in "${DEFAULT_KEYS[@]}"; do
    conf_has "$k" && continue
    [[ "$k" == MAX_WORKSPACES ]] && conf_has MAX_ENVS && continue
    printf '%s=%s\n' "$k" "$(default_value "$k")"
  done
}

root_apply() {
  local tmp
  # Questions first: without an answer nothing has changed.
  conf_has ENV_NAME || ask ENV_NAME "name of this environment, e.g. dev-server-1"
  conf_has DEV_DOMAIN || ask DEV_DOMAIN "domain of the workspaces, e.g. dev.example.com"
  conf_has SPILLWAY_OPERATOR || ask SPILLWAY_OPERATOR "operator name shown in commits, e.g. Jane Doe"
  root_actions
  set_mode "$SPILLWAY_ETC" 755
  if [[ -e "$MARKER" ]]; then set_mode "$MARKER" 600; fi
  tmp=$(mktemp "$CONF_FILE.tmp.XXXXXX")
  new_conf > "$tmp"
  if [[ -e "$CONF_FILE" ]] && cmp -s "$tmp" "$CONF_FILE"; then
    rm -f "$tmp"
  else
    set_mode "$tmp" 644
    mv -f "$tmp" "$CONF_FILE"
  fi
  set_mode "$CONF_FILE" 644
}

# as_agent <subcommand>: this file again, as the agent user with a clean environment.
# fd 9 is spillway-migrate's lock: closed here, or a container process started by a hook
# would inherit it and keep the machine locked after the migration.
as_agent() {
  local user="${AGENT_USER:-spillway-agent}" home="${AGENT_HOME:-}" self
  [[ -n "$home" ]] || home=$(getent passwd "$user" | cut -d: -f6 || true)
  [[ "$home" == /* ]] || die "cannot find the home of the agent user '$user'"
  self=$(readlink -f "${BASH_SOURCE[0]}")
  ( cd "$home" && runuser -u "$user" -- env -i HOME="$home" \
      PATH="${AGENT_PATH:-/usr/local/bin:/usr/bin:/bin}" SPILLWAY_ETC="$SPILLWAY_ETC" \
      bash "$self" "$1" </dev/null 9>&- )
}

# ============================ Agent part: the agent's home =========================

agent_setup() {
  [[ $EUID -ne 0 ]] || die "the agent part never runs as root"
  STATE="$HOME/.local/state/spillway"
  ROUTES="$HOME/.config/spillway/traefik/routes"
  EDGE_NETWORK=$(conf_raw EDGE_NETWORK); EDGE_NETWORK="${EDGE_NETWORK:-edge}"
  # runuser opens no login session: point Podman at the agent's lingering one.
  local run
  run="/run/user/$(id -u)"
  if [[ -d "$run" ]]; then export XDG_RUNTIME_DIR="$run"; fi
  if [[ -S "$run/bus" ]]; then export DBUS_SESSION_BUS_ADDRESS="unix:path=$run/bus"; fi
  shopt -s nullglob
}

state_get() { sed -n "s/^$2=//p" "$1" | tail -n1; }

# A line that only exports one of the two variables, as the README had it.
EXPORT_RE="^[[:space:]]*export[[:space:]]+(DEV_DOMAIN|SPILLWAY_OPERATOR)=(\"[^\"]*\"|'[^']*'|[^][:space:]\"';&|]*)[[:space:]]*(#.*)?\$"
has_exports() { [[ -f "$HOME/.bashrc" ]] && grep -qE "$EXPORT_RE" "$HOME/.bashrc"; }

old_skill() { [[ -d "$HOME/.claude/skills/spillway-env" ]]; }
new_skill() { [[ -f "$HOME/.claude/skills/spillway-workspace/SKILL.md" ]]; }

agent_check() {
  local sf slug wt bad=0
  for sf in "$STATE"/envs/*.env; do
    slug=$(basename "$sf" .env); wt=$(state_get "$sf" WORKTREE)
    if [[ -e "$STATE/workspaces/$slug.workspace" ]]; then
      printf '%s: both the old and the new state file exist, remove the wrong one first\n' "$slug" >&2; bad=1
    fi
    [[ -d "$wt" ]] || continue
    if [[ ! -x "$wt/.spillway/workspace.sh" ]]; then
      printf '%s: %s/.spillway/workspace.sh missing or not executable (rename the hook .spillway/env.sh in the project first)\n' "$slug" "$wt" >&2
      bad=1
    fi
  done
  return "$bad"
}

agent_plan() {
  local sf slug wt n=0 route
  for sf in "$STATE"/envs/*.env; do
    slug=$(basename "$sf" .env); wt=$(state_get "$sf" WORKTREE)
    printf 'stop env-%s (containers, networks and volumes removed)\n' "$slug"
    printf 'rm %s\n' "$ROUTES/env-$slug.yml"
    printf 'mv %s %s\n' "$sf" "$STATE/workspaces/$slug.workspace"
    if [[ -d "$wt" ]]; then
      printf 'start ws-%s\n' "$slug"
      printf 'write %s\n' "$ROUTES/ws-$slug.yml"
      n=$((n + 1))
    else
      printf 'note: %s has no worktree any more (%s), it is not started again\n' "$slug" "$wt"
    fi
  done
  for route in "$ROUTES"/env-*.yml; do
    slug=$(basename "$route" .yml); slug=${slug#env-}
    [[ -e "$STATE/envs/$slug.env" ]] || printf 'note: %s belongs to no known workspace, remove it by hand\n' "$route"
  done
  if (( n )); then
    printf '%s\n' "warning: $n live workspace(s) will be recreated with an EMPTY database: for each, the project's own hook (.spillway/workspace.sh, code from the project's repository, not from Spillway) runs as $(id -un)"
  fi
  if has_exports; then printf 'remove-exports DEV_DOMAIN SPILLWAY_OPERATOR %s\n' "$HOME/.bashrc"; fi
  if old_skill; then printf 'rm %s\n' "$HOME/.claude/skills/spillway-env"; fi
}

# old_objects <slug> container|volume|network -> the objects of exactly this old workspace, one
# per line: a label io.spillway.workspace wins over the name, and a name that also matches a
# longer known slug (env-a-2-web for "a" and "a-2") belongs to that one. Same rule as spillway-env.
old_objects() {
  local slug=$1 type=$2 list id name kind label f other others=()
  local labels='{{printf "%q" (index .Labels "io.spillway.kind")}} {{printf "%q" (index .Labels "io.spillway.workspace")}}'
  case "$type" in
    container) list=$(podman ps -a --format "{{.ID}} {{.Names}} $labels") || return 1 ;;
    volume) list=$(podman volume ls --format "{{.Name}} {{.Name}} $labels") || return 1 ;;
    network) list=$(podman network ls --format "{{.Name}} {{.Name}} ${labels//.Labels/.Network.Labels}") || return 1 ;;
  esac
  for f in "$STATE"/envs/*.env "$STATE"/workspaces/*.workspace; do
    other=$(basename "$f"); other=${other%.*}
    if (( ${#other} > ${#slug} )); then others+=("$other"); fi
  done
  while read -r id name kind label; do
    [[ -n "$id" && "$kind" != '"infra"' ]] || continue
    [[ "$type" != network || "$name" != "$EDGE_NETWORK" ]] || continue
    if [[ -n "$label" && "$label" != '""' ]]; then
      [[ "$label" == "\"$slug\"" ]] || continue
    else
      [[ "$name" == "env-$slug" || "$name" == "env-$slug"[-_]* ]] || continue
      for other in "${others[@]}"; do
        [[ "$name" != "env-$other" && "$name" != "env-$other"[-_]* ]] || continue 2
      done
    fi
    printf '%s\n' "$id"
  done <<< "$list"
}

# stop_old <slug> <worktree> <host>: the hook's down with the old names, then whatever is
# left. The hook may already be renamed in the worktree: whichever file is there gets both
# sets of variables, all naming env-<slug>.
stop_old() {
  local slug=$1 wt=$2 host=$3 hook name="env-$1"
  printf 'stop %s\n' "$name"
  for hook in .spillway/env.sh .spillway/workspace.sh; do
    [[ -x "$wt/$hook" ]] || continue
    ( cd "$wt" && SPILLWAY_ENV_SLUG="$slug" SPILLWAY_ENV_NAME="$name" SPILLWAY_ENV_HOST="$host" \
        SPILLWAY_ENV_URL="https://$host" SPILLWAY_WORKSPACE_SLUG="$slug" SPILLWAY_WORKSPACE_NAME="$name" \
        SPILLWAY_WORKSPACE_HOST="$host" SPILLWAY_WORKSPACE_URL="https://$host" \
        SPILLWAY_EDGE_NETWORK="$EDGE_NETWORK" "./$hook" down ) \
      || printf "hook 'down' failed for %s, removing what is left\n" "$slug" >&2
    break
  done
  # No -f on volumes and networks: it would also remove the containers of others using them.
  old_objects "$slug" container | xargs -r podman rm -f >/dev/null
  old_objects "$slug" volume | xargs -r podman volume rm >/dev/null
  old_objects "$slug" network | xargs -r podman network rm >/dev/null
}

# start_new <state-file>: hook up with the new names, then the route (its presence marks
# the workspace as done). A failing hook is reported and does not stop the migration.
start_new() {
  local sf=$1 slug wt host route
  slug=$(basename "$sf" .workspace); wt=$(state_get "$sf" WORKTREE); host=$(state_get "$sf" HOST)
  route="$ROUTES/ws-$slug.yml"
  if [[ ! -d "$wt" ]]; then
    printf 'note: %s has no worktree any more (%s), not started\n' "$slug" "$wt"
    return 0
  fi
  printf 'start ws-%s\n' "$slug"
  if ! ( cd "$wt" && SPILLWAY_WORKSPACE_SLUG="$slug" SPILLWAY_WORKSPACE_NAME="ws-$slug" \
      SPILLWAY_WORKSPACE_HOST="$host" SPILLWAY_WORKSPACE_URL="https://$host" \
      SPILLWAY_ENV_NAME="$(conf_raw ENV_NAME)" SPILLWAY_EDGE_NETWORK="$EDGE_NETWORK" \
      ./.spillway/workspace.sh up ); then
    printf "hook 'up' failed for %s: once the migration is done, run 'spillway-env workspace up' for its branch\n" "$slug" >&2
    return 0
  fi
  cat > "$route.tmp" <<YAML
# Managed by spillway-env - removed by 'spillway-env workspace down $slug'.
http:
  routers:
    ws-$slug:
      rule: "Host(\`$host\`)"
      entryPoints: [websecure]
      service: ws-$slug
  services:
    ws-$slug:
      loadBalancer:
        servers:
          - url: "http://ws-$slug-web:80"
YAML
  mv "$route.tmp" "$route"
  printf 'write %s\n' "$route"
}

agent_apply() {
  local sf slug
  install -d -m 700 "$STATE/workspaces" "$ROUTES"
  for sf in "$STATE"/envs/*.env; do
    slug=$(basename "$sf" .env)
    stop_old "$slug" "$(state_get "$sf" WORKTREE)" "$(state_get "$sf" HOST)"
    rm -f "$ROUTES/env-$slug.yml"
    printf 'rm %s\n' "$ROUTES/env-$slug.yml"
    mv "$sf" "$STATE/workspaces/$slug.workspace"
    printf 'mv %s %s\n' "$sf" "$STATE/workspaces/$slug.workspace"
  done
  # Also picks up the workspaces an interrupted run had stopped but not started.
  for sf in "$STATE"/workspaces/*.workspace; do
    slug=$(basename "$sf" .workspace)
    [[ -e "$ROUTES/ws-$slug.yml" ]] || start_new "$sf"
  done
  if [[ -d "$STATE/envs" ]]; then
    rmdir "$STATE/envs" 2>/dev/null || printf 'note: %s is not empty, kept\n' "$STATE/envs"
  fi
  # Only once environment.conf holds both values.
  if has_exports && conf_has DEV_DOMAIN && conf_has SPILLWAY_OPERATOR; then
    cp -p "$HOME/.bashrc" "$HOME/.bashrc.bak-spillway-$(date -u +%Y%m%dT%H%M%SZ)-$$"
    sed -i --follow-symlinks -E "\\~$EXPORT_RE~d" "$HOME/.bashrc"
    printf 'remove-exports DEV_DOMAIN SPILLWAY_OPERATOR %s\n' "$HOME/.bashrc"
  fi
  if [[ -f "$HOME/.bashrc" ]] && grep -qE '^[^#]*(DEV_DOMAIN|SPILLWAY_OPERATOR)=' "$HOME/.bashrc"; then
    printf 'note: %s still sets DEV_DOMAIN or SPILLWAY_OPERATOR, which override environment.conf: check it by hand\n' "$HOME/.bashrc"
  fi
  # The new skill comes with spillway-update, which runs before any migration.
  if old_skill; then
    if new_skill; then
      rm -rf "$HOME/.claude/skills/spillway-env"
      printf 'rm %s\n' "$HOME/.claude/skills/spillway-env"
    else
      printf 'note: skill spillway-workspace not installed, old skill spillway-env kept (run spillway-update)\n'
    fi
  fi
}

main() {
  case "${1:-}" in
    plan)
      root_actions
      as_agent agent-plan ;;
    check)
      root_check || die "preconditions failed"
      as_agent agent-check || die "preconditions failed" ;;
    apply)
      root_check || die "preconditions failed"
      as_agent agent-check || die "preconditions failed"
      root_apply
      as_agent agent-apply ;;
    agent-plan) agent_setup; agent_plan ;;
    agent-check) agent_setup; agent_check ;;
    agent-apply) agent_setup; agent_apply ;;
    *) echo "usage: $0 plan|check|apply" >&2; exit 2 ;;
  esac
}

main "$@"
