#!/usr/bin/env bash
# spillway-env: the CLI of this environment (the machine) and of its workspaces.
# One Git branch = one isolated workspace (worktree, running app, HTTPS URL).
#
#   spillway-env name                     print the environment name
#   spillway-env info [--json]            name, domain, limit, workspaces in use, layout version
#   spillway-env setup [--check]          agent-side setup (Traefik, Git identity, run queue
#                                         when SPILLWAY_RUNQ_RUNNER_* are set); --check verifies it
#   spillway-env workspace up <project-ref|repo-dir> <branch> [--base <ref>]
#                                         create worktree + workspace, print its URL
#   spillway-env workspace down <slug>    remove workspace, route and worktree (branch kept)
#   spillway-env workspace ls [--json]    list workspaces
#   spillway-env workspace stats <slug>   CPU / RAM of the workspace's containers
#
# Exit codes: 1 failure, 2 usage, 3 layout version (see spillway-migrate).
#
# Contract with the project (the per-project layer, language-agnostic):
#   - the repo provides an executable hook `.spillway/workspace.sh up|down`, run from the
#     worktree;
#   - it receives SPILLWAY_WORKSPACE_SLUG, SPILLWAY_WORKSPACE_NAME (ws-<slug>),
#     SPILLWAY_WORKSPACE_HOST, SPILLWAY_WORKSPACE_URL, SPILLWAY_ENV_NAME (the environment
#     name, empty when not configured) and SPILLWAY_EDGE_NETWORK (edge);
#   - it receives the limits to set on each container, SPILLWAY_CONTAINER_CPUS,
#     SPILLWAY_CONTAINER_MEMORY and SPILLWAY_CONTAINER_PIDS, and the only capabilities a
#     container may hold, SPILLWAY_CONTAINER_CAPABILITIES (space-separated). The limits are the
#     environment's, or those the project declares in [workspace.limits] of
#     .spillway/project.toml;
#   - after `up`, each container is checked: CPU, memory and PIDs limits, no other capability,
#     no-new-privileges, no published port, nothing shared with the environment. Otherwise
#     `workspace up` fails with "posture_violation" and stops the workspace's containers.
#     A limit that is set but above the one received is only a warning ("limit_exceeded");
#   - every container it starts is named "ws-<slug>-..." (compose: project name ws-<slug>);
#   - the web entry point joins the edge network with the alias "ws-<slug>-web" and serves
#     plain HTTP on port 80 (Traefik terminates TLS);
#   - `down` removes everything it created, volumes included (databases are disposable).
# This tool owns: slug, worktree, Traefik route, the cap on simultaneous workspaces, state.
#
# Run as spillway-agent.
set -euo pipefail

# Settings helper: next to this script, in the repo and once installed.
SETTINGS_LIB="$(dirname "${BASH_SOURCE[0]}")/spillway-settings"
[[ -r "$SETTINGS_LIB" ]] || SETTINGS_LIB="$SETTINGS_LIB.sh"
# shellcheck source=spillway-settings.sh
. "$SETTINGS_LIB"
adopt_former SPILLWAY_DEV_DOMAIN SPILLWAY_EDGE_NETWORK SPILLWAY_ROUTES_DIR SPILLWAY_STATE_DIR \
  SPILLWAY_LIMITS_FILE SPILLWAY_LAYOUT_VERSION_FILE SPILLWAY_MIGRATE_LOCK_FILE \
  SPILLWAY_GITHUB_EMAIL SPILLWAY_GITLAB_EMAIL SPILLWAY_RUNQ_RUNNER_HOST SPILLWAY_RUNQ_RUNNER_USER \
  SPILLWAY_RUNQ_RUNNER_HOSTKEY SPILLWAY_DNS_RESOLVERS

SPILLWAY_EDGE_NETWORK="${SPILLWAY_EDGE_NETWORK:-edge}"
SPILLWAY_ROUTES_DIR="${SPILLWAY_ROUTES_DIR:-$HOME/.config/spillway/traefik/routes}"
SPILLWAY_STATE_DIR="${SPILLWAY_STATE_DIR:-$HOME/.local/state/spillway/workspaces}"
# Settings and limits of this environment (shared by all projects), in a root-owned
# file so agents cannot raise their own limits. Parsed, never sourced.
SPILLWAY_LIMITS_FILE="${SPILLWAY_LIMITS_FILE:-/etc/spillway/environment.conf}"
# The ones read here.
CONF_KEYS=(SPILLWAY_ENV_NAME SPILLWAY_DEV_DOMAIN SPILLWAY_MAX_WORKSPACES
  SPILLWAY_WORKSPACE_CONTAINER_CPUS SPILLWAY_WORKSPACE_CONTAINER_MEMORY SPILLWAY_WORKSPACE_CONTAINER_PIDS)
DEFAULT_MAX_WORKSPACES=4   # same value as SPILLWAY_MAX_WORKSPACES in vps/bootstrap.sh
# Agent setup scripts and on-machine checks, installed by spillway-update.
SPILLWAY_LIB="${SPILLWAY_LIB:-/usr/local/lib/spillway}"
WAIT_SECONDS="${SPILLWAY_WORKSPACE_WAIT:-600}"
SLUG_MAX=40
# Limits handed to the project hook for each container, when the settings file has none
# (same values in bin/spillway-group.sh and vps/bootstrap.sh).
DEFAULT_CONTAINER_CPUS=1
DEFAULT_CONTAINER_MEMORY=512m
DEFAULT_CONTAINER_PIDS=256
# The only capabilities a workspace container may hold (operator decision, 2026-12-22). Same list
# as AddedCapability in crates/spillway-engine/src/spec.rs (a bats test compares them).
ALLOWED_CAPABILITIES="CHOWN DAC_OVERRIDE FOWNER KILL NET_BIND_SERVICE SETGID SETUID"
STOP_GRACE_SECONDS=10
HOOK=".spillway/workspace.sh"

# --- Layout guard (see spillway-migrate) -------------------------------------
# These tools refuse to run (exit code 3) when the machine's layout version differs
# from LAYOUT_VERSION; read-only subcommands still run, with a warning on stderr.
LAYOUT_VERSION=6
SPILLWAY_LAYOUT_VERSION_FILE="${SPILLWAY_LAYOUT_VERSION_FILE:-/etc/spillway/layout-version}"
SPILLWAY_MIGRATE_LOCK_FILE="${SPILLWAY_MIGRATE_LOCK_FILE:-/run/spillway/spillway-migrate.lock}"
LAYOUT_EXIT_CODE=3

log() { printf '[spillway-env] %s\n' "$*" >&2; }
die() { printf '[spillway-env] ERROR: %s\n' "$*" >&2; exit 1; }
usage() { printf '[spillway-env] ERROR: %s\n' "$*" >&2; exit 2; }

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

# route_yaml <slug> <host> -> Traefik dynamic configuration for one workspace
route_yaml() {
  cat <<EOF
# Managed by spillway-env - removed by 'spillway-env workspace down $1'.
http:
  routers:
    ws-$1:
      rule: "Host(\`$2\`)"
      entryPoints: [websecure]
      service: ws-$1
  services:
    ws-$1:
      loadBalancer:
        servers:
          - url: "http://ws-$1-web:80"
EOF
}

# conf_unreadable <file> -> 0 when the file cannot be read although it exists, or may
# exist (its directory is not searchable); 1 when it is readable or genuinely missing
conf_unreadable() {
  local dir
  [[ ! -r "$1" ]] || return 1
  [[ ! -e "$1" ]] || return 0
  dir=$(dirname "$1")
  [[ -d "$dir" && ! -x "$dir" ]]
}

# max_workspaces <limits-file> -> SPILLWAY_MAX_WORKSPACES from the file, default otherwise
# (with a warning on stderr when the file is there but unreadable)
max_workspaces() {
  local value
  if conf_unreadable "$1"; then
    log "WARNING: cannot read $1, using the default SPILLWAY_MAX_WORKSPACES=$DEFAULT_MAX_WORKSPACES"
  fi
  value=$(sed -n "s/^$(conf_key "$1" SPILLWAY_MAX_WORKSPACES)=\\([0-9][0-9]*\\)$/\\1/p" "$1" 2>/dev/null | tail -n1)
  printf '%s\n' "${value:-$DEFAULT_MAX_WORKSPACES}"
}

# env_name <limits-file> -> SPILLWAY_ENV_NAME from the file (a DNS label), empty otherwise
env_name() {
  local value
  value=$(conf_get "$1" SPILLWAY_ENV_NAME)
  [[ "$value" =~ ^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$ ]] || value=""
  printf '%s\n' "$value"
}

# container_limits <limits-file> -> "<cpus> <memory> <pids>" for each workspace container: the
# SPILLWAY_WORKSPACE_CONTAINER_* settings, the default for a missing, malformed or zero
# ("unlimited") one
container_limits() {
  local cpus memory pids
  cpus=$(conf_get "$1" SPILLWAY_WORKSPACE_CONTAINER_CPUS)
  memory=$(conf_get "$1" SPILLWAY_WORKSPACE_CONTAINER_MEMORY)
  pids=$(conf_get "$1" SPILLWAY_WORKSPACE_CONTAINER_PIDS)
  [[ "$cpus" =~ ^[0-9]{1,4}(\.[0-9]+)?$ && "$cpus" =~ [1-9] ]] || cpus=$DEFAULT_CONTAINER_CPUS
  [[ "$memory" =~ ^[1-9][0-9]{0,8}[kmg]$ ]] || memory=$DEFAULT_CONTAINER_MEMORY
  [[ "$pids" =~ ^[1-9][0-9]{0,8}$ ]] || pids=$DEFAULT_CONTAINER_PIDS
  printf '%s %s %s\n' "$cpus" "$memory" "$pids"
}

# project_limits <worktree> -> "<cpus> <memory> <pids>" declared in [workspace.limits] of its
# .spillway/project.toml, "-" for each one not declared. The file is untrusted: a real TOML parser
# reads it as data (never sourced or evaluated), its size is bounded, and only values of the
# expected type and bounds (those of specs/project-definition.schema.json) are printed. Anything
# else is ignored with a warning that does not repeat it.
# (same function in bin/spillway-env.sh and bin/spillway-group.sh)
project_limits() {
  local file="$1/.spillway/project.toml" out="" line
  if [[ -e "$file" ]]; then
    out=$(python3 -I - "$file" 2>/dev/null <<'PY'
import os, re, stat, sys, tomllib
MAX_BYTES = 64 * 1024
fd = os.open(sys.argv[1], os.O_RDONLY | os.O_NONBLOCK)  # a named pipe must not block
if not stat.S_ISREG(os.fstat(fd).st_mode):
    sys.exit(1)
with os.fdopen(fd, "rb") as f:
    data = f.read(MAX_BYTES + 1)
if len(data) > MAX_BYTES:
    sys.exit(1)
workspace = tomllib.loads(data.decode("utf-8")).get("workspace", {})
limits = workspace.get("limits", {}) if isinstance(workspace, dict) else None
if not isinstance(limits, dict):
    sys.exit(1)
def cpus(v):
    if type(v) in (int, float) and 0.01 <= v <= 1024:
        return f"{v:.9f}".rstrip("0").rstrip(".")
def memory(v):
    if type(v) is str and re.fullmatch(r"[89]m|[1-9][0-9]{1,5}m|[1-9][0-9]{0,2}g", v):
        return v
def pids(v):
    if type(v) is int and 1 <= v <= 4194304:
        return str(v)
out = []
for name, check in (("cpus", cpus), ("memory", memory), ("pids", pids)):
    value = check(limits[name]) if name in limits else "-"
    if value is None:
        print(f"invalid {name}")
    out.append(value or "-")
if set(limits) - {"cpus", "memory", "pids"}:
    print("unknown field")
print("limits", *out)
PY
    ) || { log "WARNING: cannot read the limits of $file (see 'spillway-project check'), using the environment's"; out=""; }
  fi
  while IFS= read -r line; do
    case "$line" in
      "limits "*) printf '%s\n' "${line#limits }"; return 0 ;;
      ?*) log "WARNING: $file: [workspace.limits]: $line, ignored (see 'spillway-project check')" ;;
    esac
  done <<< "$out"
  printf -- '- - -\n'
}

# applicable_limits <limits-file> <worktree> -> "<cpus> <memory> <pids>" for each container of
# this workspace: what the project declares, else the environment's value
# (same function in bin/spillway-env.sh and bin/spillway-group.sh)
applicable_limits() {
  local cpus memory pids p_cpus p_memory p_pids
  read -r cpus memory pids <<< "$(container_limits "$1")"
  read -r p_cpus p_memory p_pids <<< "$(project_limits "$2")"
  [[ "$p_cpus" == - ]] || cpus=$p_cpus
  [[ "$p_memory" == - ]] || memory=$p_memory
  [[ "$p_pids" == - ]] || pids=$p_pids
  printf '%s %s %s\n' "$cpus" "$memory" "$pids"
}

# nano_cpus <decimal> -> billionths of a CPU, the engine's unit; digits beyond are dropped
nano_cpus() {
  local whole=${1%%.*} part=""
  [[ "$1" != *.* ]] || part=${1#*.}
  part="${part}000000000"
  printf '%s\n' "$(( 10#$whole * 1000000000 + 10#${part:0:9} ))"
}

# memory_bytes <n>k|m|g -> bytes
memory_bytes() {
  case "$1" in
    *k) printf '%s\n' "$(( ${1%k} << 10 ))" ;;
    *m) printf '%s\n' "$(( ${1%m} << 20 ))" ;;
    *) printf '%s\n' "$(( ${1%g} << 30 ))" ;;
  esac
}

# cpus_text <nano-cpus> -> decimal number of CPUs (1500000000 -> 1.5)
cpus_text() {
  local part
  printf -v part '%09d' "$(( $1 % 1000000000 ))"
  while [[ "$part" == *0 ]]; do part=${part%0}; done
  printf '%s\n' "$(( $1 / 1000000000 ))${part:+.$part}"
}

# memory_text <bytes> -> "512m" for a whole number of MiB, else "<n> bytes"
memory_text() {
  if (( $1 % 1048576 )); then printf '%s bytes\n' "$1"; else printf '%sm\n' "$(( $1 / 1048576 ))"; fi
}

# limit_excesses <cpus> <memory> <pids>: reads the facts of one container on stdin (see
# container_facts), prints one line per limit above these applicable ones. Same rules and wording
# as the Rust posture::excesses. A missing or unreadable limit is not listed here: it is a
# violation (posture_violations).
limit_excesses() {
  local key value cpus memory pids=$3
  cpus=$(nano_cpus "$1"); memory=$(memory_bytes "$2")
  while read -r key value; do
    # At most 18 digits: more could overflow the arithmetic, and no kernel limit is that large.
    [[ "$value" =~ ^[1-9][0-9]{0,17}$ ]] || continue
    case "$key" in
      cpus) (( value <= cpus )) \
        || printf 'CPU limit %s is above the applicable limit %s (criterion 4)\n' "$(cpus_text "$value")" "$(cpus_text "$cpus")" ;;
      memory) (( value <= memory )) \
        || printf 'memory limit %s is above the applicable limit %s (criterion 4)\n' "$(memory_text "$value")" "$(memory_text "$memory")" ;;
      pids) (( value <= pids )) \
        || printf 'PIDs limit %s is above the applicable limit %s (criterion 4)\n' "$value" "$pids" ;;
    esac
  done
}

# owns_object <slug> <name> <kind-label> <workspace-label> [<other-slug>...] -> 0 when the
# container, volume or network belongs to the workspace: what a command may act on. A label wins over the name; a name that
# also matches a longer known slug (ws-demo-2-web for "demo" and "demo-2") belongs to that one.
owns_object() {
  local slug=$1 name=$2 kind=$3 label=$4 other
  shift 4
  [[ "$kind" != infra ]] || return 1
  if [[ -n "$label" ]]; then [[ "$label" == "$slug" ]]; return; fi
  [[ "$name" == "ws-$slug" || "$name" == "ws-$slug"[-_]* ]] || return 1
  for other in "$@"; do
    (( ${#other} > ${#slug} )) || continue
    [[ "$name" != "ws-$other" && "$name" != "ws-$other"[-_]* ]] || return 1
  done
}

# audits_object <slug> <name> <workspace-label> -> 0 when the posture check covers the
# container: its name begins like the workspace's, whatever its labels and even when a longer
# known slug matches it too, or it is labelled for this workspace. The project sets the labels, so
# none of them exempts it. Spillway's proxy needs no exemption: its fixed name, traefik, is not a
# workspace name and it has no workspace label.
audits_object() {
  local slug=$1 name=$2 label=$3
  [[ "$label" == "$slug" || "$name" == "ws-$slug" || "$name" == "ws-$slug"[-_]* ]]
}

# exposes_socket <path> <engine-socket> -> 0 when mounting <path> gives access to an engine
# socket: the socket itself, a directory above it, or a file with an engine's usual name
exposes_socket() {
  local path=${1%/} socket
  case "${path##*/}" in podman.sock|docker.sock|containerd.sock|crio.sock) return 0 ;; esac
  for socket in /run/podman/podman.sock /run/docker.sock "$2"; do
    [[ -z "$socket" || "$socket/" != "$path"/* ]] || return 0
  done
  return 1
}

# posture_violations <engine-socket> [<sibling-id>...]: reads the facts of one container on
# stdin (see container_facts), prints one line per broken criterion of section 9 of
# specs/spec-container-engine.md. Same rules and wording as the Rust posture::audit. Facts that
# are missing or not understood are a violation, never "safe".
posture_violations() {
  local socket=$1 key value id real nnp=0 complete=0 mounted=0 devices=0 known
  local caps="" spaces="" ports="" privileged="" network="" cpus="" memory="" pids="" odd=""
  shift
  while read -r key value; do
    # Free text comes quoted by the engine; an escape in it is not decoded.
    if [[ "$value" == \"*\" ]]; then value=${value#\"}; value=${value%\"}; fi
    case "$key" in
      "") ;;
      privileged) privileged=$value ;;
      network) network=$value ;;
      pid|ipc|uts) case "$value" in host|ns:*) spaces+="${spaces:+, }$key" ;; esac ;;
      cap) [[ " $ALLOWED_CAPABILITIES " == *" ${value#CAP_} "* || ", $caps," == *", $value,"* ]] \
             || caps+="${caps:+, }$value" ;;
      security) case "$value" in no-new-privileges|no-new-privileges:true) nnp=1 ;; esac ;;
      cpus) cpus=$value ;;
      memory) memory=$value ;;
      pids) pids=$value ;;
      device) devices=1 ;;
      port) ports+="${ports:+, }$value" ;;
      mount)
        if [[ "$value" == *\\* ]]; then odd="a mount path has special characters"; continue; fi
        [[ -n "$value" ]] || continue
        real=$(realpath -m -- "$value" 2>/dev/null) || real=$value
        if exposes_socket "$value" "$socket" || exposes_socket "$real" "$socket"; then mounted=1; fi ;;
      end) complete=1 ;;
      *) odd="unexpected answer of the engine" ;;
    esac
  done
  (( complete )) || odd="incomplete answer of the engine"
  [[ "$privileged" == true || "$privileged" == false ]] || odd=${odd:-"incomplete answer of the engine"}
  [[ -z "$odd" ]] || printf 'cannot be inspected: %s (criterion 8)\n' "$odd"
  (( ! mounted )) || printf 'the container engine socket is mounted (criterion 2)\n'
  if [[ "$privileged" == true ]]; then printf 'privileged container (criterion 3)\n'
  elif [[ -n "$caps" ]]; then printf 'capabilities not allowed: %s (criterion 3)\n' "$caps"; fi
  (( nnp )) || printf 'no-new-privileges is off (criterion 3)\n'
  (( ! devices )) || printf 'access to devices of the environment (criterion 3)\n'
  [[ "$cpus" =~ ^[1-9][0-9]*$ ]] || printf 'no CPU limit (criterion 4)\n'
  [[ "$memory" =~ ^[1-9][0-9]*$ ]] || printf 'no memory limit (criterion 4)\n'
  [[ "$pids" =~ ^[1-9][0-9]*$ ]] || printf 'no PIDs limit (criterion 4)\n'
  case "$network" in
    host|ns:*) printf "shares the environment's network (criterion 5)\n" ;;
    container:*)
      known=0
      for id in "$@"; do [[ "$network" != "container:$id" ]] || known=1; done
      (( known )) || printf 'shares the network of a container outside the workspace (criterion 5)\n' ;;
  esac
  [[ -z "$spaces" ]] || printf 'shares environment namespaces: %s (criterion 5)\n' "$spaces"
  [[ -z "$ports" ]] || printf 'published ports: %s (criterion 5)\n' "$ports"
}

# dev_domain <limits-file> -> $SPILLWAY_DEV_DOMAIN, then the one in the file, empty otherwise
dev_domain() { printf '%s\n' "${SPILLWAY_DEV_DOMAIN:-$(conf_get "$1" SPILLWAY_DEV_DOMAIN)}"; }

# json_string <value> -> JSON string, or null when empty
json_string() {
  local v=$1
  [[ -n "$v" ]] || { printf 'null'; return 0; }
  v=${v//\\/\\\\}; v=${v//\"/\\\"}
  printf '"%s"' "$v"
}

# renamed_command <command> -> 0 for a workspace verb that moved under `workspace`
renamed_command() { case "$1" in up|down|ls|stats) return 0 ;; *) return 1 ;; esac; }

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
    printf '[spillway-env] layout check: migration in progress (%s held)\n' "$SPILLWAY_MIGRATE_LOCK_FILE" >&2
    return "$LAYOUT_EXIT_CODE"
  fi
  current=$(cat "$SPILLWAY_LAYOUT_VERSION_FILE" 2>/dev/null || true)
  cmp=$(compare_layout "$current" "$expected")
  case "$cmp" in
    equal) return 0 ;;
    lower)   printf "[spillway-env] layout v%s, these tools expect v%s: the operator must run 'spillway-migrate apply'\n" "$current" "$expected" >&2 ;;
    higher)  printf '[spillway-env] layout v%s is newer than these tools (v%s): the operator must run spillway-update\n' "$current" "$expected" >&2 ;;
    unknown) printf '[spillway-env] layout version unknown: the operator must run spillway-update\n' >&2 ;;
  esac
  return "$LAYOUT_EXIT_CODE"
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

state_file() { printf '%s/%s.workspace\n' "$SPILLWAY_STATE_DIR" "$1"; }
state_get() { sed -n "s/^$2=//p" "$(state_file "$1")"; }
workspace_count() { { find "$SPILLWAY_STATE_DIR" -maxdepth 1 -name '*.workspace' 2>/dev/null || true; } | wc -l; }

# other_slugs <slug> -> every other workspace known on this environment
other_slugs() {
  local f s
  for f in "$SPILLWAY_STATE_DIR"/*.workspace; do
    s=$(basename "$f" .workspace)
    [[ ! -f "$f" || "$s" == "$1" ]] || printf '%s\n' "$s"
  done
}

# --- Podman helpers ----------------------------------------------------------

# One "key value" line per fact. Free text that a project chooses is quoted (%q), so it cannot
# add a line. A field the engine does not have makes the call fail.
FACTS_FORMAT='privileged {{.HostConfig.Privileged}}
network {{printf "%q" .HostConfig.NetworkMode}}
pid {{printf "%q" .HostConfig.PidMode}}
ipc {{printf "%q" .HostConfig.IpcMode}}
uts {{printf "%q" .HostConfig.UTSMode}}
cpus {{.HostConfig.NanoCpus}}
memory {{.HostConfig.Memory}}
pids {{.HostConfig.PidsLimit}}
{{range .HostConfig.CapAdd}}cap {{.}}
{{end}}{{range .EffectiveCaps}}cap {{.}}
{{end}}{{range .HostConfig.SecurityOpt}}security {{printf "%q" .}}
{{end}}{{range .HostConfig.Devices}}device {{printf "%q" .PathOnHost}}
{{end}}{{range $port, $to := .HostConfig.PortBindings}}port {{$port}}
{{end}}{{range .Mounts}}{{if eq .Type "volume"}}volume {{.Name}}{{else}}mount {{printf "%q" .Source}}{{end}}
{{end}}end'

# container_facts <id> -> facts for posture_violations. A volume counts for what it mounts: one
# with a "device" option is a bind mount in disguise.
container_facts() {
  local facts key value options option device
  facts=$(podman inspect --type container --format "$FACTS_FORMAT" "$1" 2>/dev/null) || return 1
  while read -r key value; do
    if [[ "$key" != volume ]]; then printf '%s %s\n' "$key" "$value"; continue; fi
    options=$(podman volume inspect --format '{{range $k, $v := .Options}}{{$k}} {{printf "%q" $v}}
{{end}}' "$value" 2>/dev/null) || return 1
    while read -r option device; do
      [[ "${option,,}" != device ]] || printf 'mount %s\n' "$device"
    done <<< "$options"
  done <<< "$facts"
}

# workspace_objects <slug> container|running|volume|network|audit -> "<id> <name>" of each such
# object of exactly this workspace (see owns_object); "audit": the containers the posture check
# covers (see audits_object), never to be removed on that basis. The only place that decides what
# a command on a workspace may touch: never filter by name elsewhere. "container" is any state.
workspace_objects() {
  local slug=$1 type=$2 list id name kind label others
  # Tabs between the fields: a label may hold spaces, and %q escapes the tabs it holds.
  local labels=$'{{printf "%q" (index .Labels "io.spillway.kind")}}\t{{printf "%q" (index .Labels "io.spillway.workspace")}}'
  case "$type" in
    container|audit) list=$(podman ps -a --no-trunc --format "{{.ID}}"$'\t'"{{.Names}}"$'\t'"$labels") || return 1 ;;
    running) list=$(podman ps --no-trunc --format "{{.ID}}"$'\t'"{{.Names}}"$'\t'"$labels") || return 1 ;;
    volume) list=$(podman volume ls --format "{{.Name}}"$'\t'"{{.Name}}"$'\t'"$labels") || return 1 ;;
    # Here .Labels is the printed text; the map is one level down.
    network) list=$(podman network ls --format "{{.Name}}"$'\t'"{{.Name}}"$'\t'"${labels//.Labels/.Network.Labels}") || return 1 ;;
    *) return 1 ;;
  esac
  mapfile -t others < <(other_slugs "$slug")
  while IFS=$'\t' read -r id name kind label; do
    [[ -n "$id" ]] || continue
    [[ "$type" != network || "$name" != "$SPILLWAY_EDGE_NETWORK" ]] || continue
    kind=${kind#\"}; label=${label#\"}
    kind=${kind%\"}; label=${label%\"}
    if [[ "$type" == audit ]]; then
      audits_object "$slug" "$name" "$label" || continue
    else
      owns_object "$slug" "$name" "$kind" "$label" "${others[@]}" || continue
    fi
    printf '%s %s\n' "$id" "$name"
  done <<< "$list"
}

# remove_leftovers <slug>: remove its containers, then volumes, then networks. A failure is
# reported and does not stop the others; returns 1 when something may be left. No -f on volumes
# and networks: it would also remove the containers of others that use them.
remove_leftovers() {
  local slug=$1 type list ids force failed=0
  for type in container volume network; do
    if ! list=$(workspace_objects "$slug" "$type"); then
      log "cannot list the ${type}s of ws-$slug"; failed=1; continue
    fi
    [[ -n "$list" ]] || continue
    mapfile -t ids < <(cut -d' ' -f1 <<< "$list")
    force=(); [[ "$type" != container ]] || force=(-f)
    podman "$type" rm "${force[@]}" "${ids[@]}" >/dev/null \
      || { log "could not remove every $type of ws-$slug (see above)"; failed=1; }
  done
  return "$failed"
}

# check_posture <slug> <cpus> <memory> <pids>: audit the containers of audits_object. On a
# violation, name each container and criterion on stderr, stop all the audited containers and
# return 1. One that is of a longer known workspace is stopped only for what it breaks itself.
# A limit above the given (applicable) one is only a warning on stderr.
check_posture() {
  local slug=$1 list socket facts found id name line violated=0 ids=() names=() i
  list=$(workspace_objects "$slug" audit) || { log "posture check: cannot list the containers"; return 1; }
  while read -r id name; do
    [[ -z "$id" ]] || { ids+=("$id"); names+=("$name"); }
  done <<< "$list"
  (( ${#ids[@]} )) || return 0
  local others theirs=()
  mapfile -t others < <(other_slugs "$slug")
  for i in "${!ids[@]}"; do
    # Named after a longer workspace: left running unless it is at fault itself.
    owns_object "$slug" "${names[$i]}" "" "" "${others[@]}" || theirs[i]=1
  done
  socket=$(podman info --format '{{.Host.RemoteSocket.Path}}') \
    || { log "posture check: cannot read the engine's settings"; socket=""; violated=1; }
  for i in "${!ids[@]}"; do
    if facts=$(container_facts "${ids[$i]}"); then
      while IFS= read -r line; do
        [[ -z "$line" ]] || log "WARNING: limit_exceeded: ${names[$i]}: $line"
      done <<< "$(limit_excesses "$2" "$3" "$4" <<< "$facts")"
      found=$(posture_violations "${socket#unix://}" "${ids[@]}" <<< "$facts")
    elif podman container exists "${ids[$i]}"; then
      found="cannot be inspected (criterion 8)"
    elif (( $? == 1 )); then
      continue   # removed since it was listed
    else
      found="cannot be inspected (criterion 8)"
    fi
    [[ -n "$found" ]] || continue
    violated=1
    theirs[i]=""
    while IFS= read -r line; do log "posture_violation: ${names[$i]}: $line"; done <<< "$found"
  done
  (( violated )) || return 0
  for i in "${!ids[@]}"; do
    [[ -z "${theirs[i]:-}" ]] || continue
    podman stop -t "$STOP_GRACE_SECONDS" "${ids[$i]}" >/dev/null \
      || log "could not stop ${names[$i]}: it may still run"
  done
  return 1
}

# --- Project hook ------------------------------------------------------------

run_hook() { # action slug worktree cpus memory pids
  local host="$2.$SPILLWAY_DEV_DOMAIN"
  [[ -x "$3/$HOOK" ]] || die "$3/$HOOK missing or not executable (see contract in spillway-env --help)"
  ( cd "$3" && SPILLWAY_WORKSPACE_SLUG="$2" SPILLWAY_WORKSPACE_NAME="ws-$2" \
      SPILLWAY_WORKSPACE_HOST="$host" SPILLWAY_WORKSPACE_URL="https://$host" \
      SPILLWAY_ENV_NAME="$(env_name "$SPILLWAY_LIMITS_FILE")" SPILLWAY_EDGE_NETWORK="$SPILLWAY_EDGE_NETWORK" \
      SPILLWAY_CONTAINER_CPUS="$4" SPILLWAY_CONTAINER_MEMORY="$5" \
      SPILLWAY_CONTAINER_PIDS="$6" SPILLWAY_CONTAINER_CAPABILITIES="$ALLOWED_CAPABILITIES" \
      "./$HOOK" "$1" )
}

# HTTP status of the workspace as Traefik serves it, from the machine itself (nftables
# redirects local 443 to Traefik).
workspace_status() {
  curl -s -o /dev/null -w '%{http_code}' --max-time 10 --resolve "$1:443:127.0.0.1" "https://$1/" || true
}

# --- Commands --------------------------------------------------------------

cmd_up() {
  local repo="" branch="" base="" slug host worktree
  while [[ $# -gt 0 ]]; do
    case "$1" in
      --base) base=${2:?--base needs a ref}; shift 2 ;;
      *) if [[ -z "$repo" ]]; then repo=$1; elif [[ -z "$branch" ]]; then branch=$1; else usage "unexpected argument: $1"; fi; shift ;;
    esac
  done
  [[ -n "$repo" && -n "$branch" ]] || usage "usage: spillway-env workspace up <project-ref|repo-dir> <branch> [--base <ref>]"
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
  host="$slug.$SPILLWAY_DEV_DOMAIN"
  install -d -m 700 "$SPILLWAY_STATE_DIR" "$SPILLWAY_ROUTES_DIR" "$pdir/worktrees"

  if [[ -f "$(state_file "$slug")" ]]; then
    [[ "$(state_get "$slug" BRANCH)" == "$branch" && "$(state_get "$slug" REPO)" == "$repo" ]] \
      || die "slug '$slug' is already used by $(state_get "$slug" REPO) $(state_get "$slug" BRANCH)"
    log "workspace $slug already exists, re-running the project hook"
    worktree=$(state_get "$slug" WORKTREE)
  else
    local limit; limit=$(max_workspaces "$SPILLWAY_LIMITS_FILE")
    (( $(workspace_count) < limit )) || die "limit reached: $limit workspaces (SPILLWAY_MAX_WORKSPACES in $SPILLWAY_LIMITS_FILE); remove one with 'spillway-env workspace down <slug>'"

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

  log "starting the workspace ($HOOK up)"
  local hook_ok=1 cpus memory pids
  # Read once, before the hook: it must not change what its containers are checked against.
  read -r cpus memory pids <<< "$(applicable_limits "$SPILLWAY_LIMITS_FILE" "$worktree")"
  run_hook up "$slug" "$worktree" "$cpus" "$memory" "$pids" || hook_ok=0
  # Even when the hook failed: what it started before failing is still running.
  check_posture "$slug" "$cpus" "$memory" "$pids" \
    || die "posture_violation: the containers of ws-$slug were stopped (see above); fix the project's container settings, then re-run 'spillway-env workspace up' (what a project must declare: README, 'Project contract')"
  (( hook_ok )) || die "project hook failed; inspect, then 'spillway-env workspace down $slug'"

  route_yaml "$slug" "$host" > "$SPILLWAY_ROUTES_DIR/ws-$slug.yml.tmp"
  mv "$SPILLWAY_ROUTES_DIR/ws-$slug.yml.tmp" "$SPILLWAY_ROUTES_DIR/ws-$slug.yml"

  log "waiting for https://$host (up to ${WAIT_SECONDS}s)"
  local status="" waited=0
  while (( waited < WAIT_SECONDS )); do
    status=$(workspace_status "$host")
    case "$status" in 000|404|502|503|504) sleep 5; waited=$((waited + 5)) ;; *) break ;; esac
  done
  case "$status" in
    000|404|502|503|504) die "https://$host still answers $status; check the containers of ws-$slug" ;;
  esac
  printf 'https://%s\n' "$host"
}

cmd_down() {
  local slug=${1:-}
  [[ $# -eq 1 && -n "$slug" ]] || usage "usage: spillway-env workspace down <slug>"
  [[ -f "$(state_file "$slug")" ]] || die "unknown workspace: $slug (see spillway-env workspace ls)"
  local repo worktree cpus memory pids
  repo=$(state_get "$slug" REPO); worktree=$(state_get "$slug" WORKTREE)

  rm -f "$SPILLWAY_ROUTES_DIR/ws-$slug.yml"
  if [[ -x "$worktree/$HOOK" ]]; then
    read -r cpus memory pids <<< "$(applicable_limits "$SPILLWAY_LIMITS_FILE" "$worktree")"
    run_hook down "$slug" "$worktree" "$cpus" "$memory" "$pids" || log "project hook 'down' failed, removing leftover containers"
  else
    log "WARNING: $worktree/$HOOK missing or not executable: skipping the project's 'down', removing the workspace's own containers, volumes and networks"
  fi
  # Safety net: whatever the hook left behind. State and worktree stay until it is all gone, so
  # that 'down' can be run again.
  remove_leftovers "$slug" || die "workspace $slug is not fully removed; fix the cause above, then re-run 'spillway-env workspace down $slug'"
  if [[ -d "$worktree" ]]; then
    git -C "$repo" worktree remove --force "$worktree" || log "could not remove worktree $worktree"
  fi
  git -C "$repo" worktree prune
  rm -f "$(state_file "$slug")"
  log "workspace $slug removed (branch kept)"
}

cmd_ls() {
  local json=${1:-} f slug first=1 running
  shopt -s nullglob
  [[ "$json" == --json ]] && printf '['
  [[ "$json" == --json ]] || printf '%-42s %-30s %-10s %s\n' SLUG BRANCH CONTAINERS URL
  for f in "$SPILLWAY_STATE_DIR"/*.workspace; do
    slug=$(basename "$f" .workspace)
    running=$(workspace_objects "$slug" running | wc -l)
    if [[ "$json" == --json ]]; then
      (( first )) || printf ','
      first=0
      # A branch name of a hostile repository may hold quotes.
      printf '{"slug":%s,"branch":%s,"containers":%d,"url":%s,"worktree":%s}' \
        "$(json_string "$slug")" "$(json_string "$(state_get "$slug" BRANCH)")" "$running" \
        "$(json_string "https://$(state_get "$slug" HOST)")" "$(json_string "$(state_get "$slug" WORKTREE)")"
    else
      printf '%-42s %-30s %-10s https://%s\n' "$slug" "$(state_get "$slug" BRANCH)" "$running" "$(state_get "$slug" HOST)"
    fi
  done
  [[ "$json" == --json ]] && printf ']\n'
  return 0
}

cmd_stats() {
  local slug=${1:-}
  [[ $# -eq 1 && -n "$slug" ]] || usage "usage: spillway-env workspace stats <slug>"
  [[ -f "$(state_file "$slug")" ]] || die "unknown workspace: $slug (see spillway-env workspace ls)"
  local list ids
  list=$(workspace_objects "$slug" running) || die "cannot list the containers of $slug"
  [[ -n "$list" ]] || { log "no running container for $slug"; return 0; }
  mapfile -t ids < <(cut -d' ' -f1 <<< "$list")
  podman stats --no-stream --format 'table {{.Name}}\t{{.CPUPerc}}\t{{.MemUsage}}\t{{.PIDs}}' "${ids[@]}"
}

cmd_name() {
  local name
  name=$(env_name "$SPILLWAY_LIMITS_FILE")
  [[ -n "$name" ]] || die "not configured: no valid SPILLWAY_ENV_NAME in $SPILLWAY_LIMITS_FILE (the operator sets it, as root)"
  printf '%s\n' "$name"
}

cmd_info() {
  local json=${1:-} name domain limit used layout
  [[ $# -le 1 && ( -z "$json" || "$json" == --json ) ]] || usage "usage: spillway-env info [--json]"
  name=$(env_name "$SPILLWAY_LIMITS_FILE")
  domain=$(dev_domain "$SPILLWAY_LIMITS_FILE")
  limit=$(max_workspaces "$SPILLWAY_LIMITS_FILE")
  used=$(workspace_count)
  layout=$(cat "$SPILLWAY_LAYOUT_VERSION_FILE" 2>/dev/null || true)
  [[ "$layout" =~ ^[0-9]+$ ]] || layout=""
  if [[ "$json" == --json ]]; then
    printf '{"name":%s,"domain":%s,"limits":{"max_workspaces":%d},"usage":{"workspaces":%d},"layout_version":%s}\n' \
      "$(json_string "$name")" "$(json_string "$domain")" "$((10#$limit))" "$used" "${layout:-null}"
  else
    printf '%-16s %s\n' NAME "${name:-(not configured)}" DOMAIN "${domain:-(not configured)}" \
      MAX_WORKSPACES "$limit" WORKSPACES "$used" LAYOUT "${layout:-(unknown)}"
  fi
}

# Agent side only: the root side (vps/*.sh) stays in root scripts, setup never escalates.
cmd_setup() {
  local script v scripts=(traefik-setup git-identity-setup) required=(SPILLWAY_DNS_RESOLVERS SPILLWAY_GITHUB_EMAIL SPILLWAY_GITLAB_EMAIL)
  [[ $# -eq 0 || ( $# -eq 1 && "$1" == --check ) ]] || usage "usage: spillway-env setup [--check]"
  if [[ "${1:-}" == --check ]]; then
    script="$SPILLWAY_LIB/verify/verify-workspaces.sh"
    [[ -r "$script" ]] || die "$script missing: the operator must run spillway-update"
    bash "$script"
    return
  fi
  # The run queue is optional: an environment may have no runner.
  if [[ -n "${SPILLWAY_RUNQ_RUNNER_HOST:-}${SPILLWAY_RUNQ_RUNNER_USER:-}${SPILLWAY_RUNQ_RUNNER_HOSTKEY:-}" ]]; then
    scripts+=(runq-client-setup)
    required+=(SPILLWAY_RUNQ_RUNNER_HOST SPILLWAY_RUNQ_RUNNER_USER SPILLWAY_RUNQ_RUNNER_HOSTKEY)
  fi
  for script in "${scripts[@]}"; do
    [[ -r "$SPILLWAY_LIB/setup/$script.sh" ]] || die "$SPILLWAY_LIB/setup/$script.sh missing: the operator must run spillway-update"
  done
  # Checked up front, so a missing value does not stop the setup half-way.
  for v in "${required[@]}"; do
    [[ -n "${!v:-}" ]] || die "set $v (DNS servers: see traefik-setup.sh; commit e-mails: see git-identity-setup.sh; runner: see runq-client-setup.sh)"
  done
  for script in "${scripts[@]}"; do
    log "setup: $script"
    bash "$SPILLWAY_LIB/setup/$script.sh" || die "$script failed; fix the cause and re-run 'spillway-env setup'"
  done
  [[ " ${scripts[*]} " == *" runq-client-setup "* ]] \
    || log "run queue: SPILLWAY_RUNQ_RUNNER_HOST, SPILLWAY_RUNQ_RUNNER_USER and SPILLWAY_RUNQ_RUNNER_HOSTKEY not set, left as it is"
  log "setup done; check it with 'spillway-env setup --check'"
}

# need_domain: resolve SPILLWAY_DEV_DOMAIN (environment, then settings file) and export it for the
# scripts started from here; fail when neither has it.
need_domain() {
  SPILLWAY_DEV_DOMAIN=$(dev_domain "$SPILLWAY_LIMITS_FILE")
  [[ -n "$SPILLWAY_DEV_DOMAIN" ]] || die "set SPILLWAY_DEV_DOMAIN in $SPILLWAY_LIMITS_FILE (as root) to the dev domain, e.g. dev.example.com"
  export SPILLWAY_DEV_DOMAIN
}

main() {
  [[ $EUID -ne 0 || "${SPILLWAY_ALLOW_ROOT:-}" == 1 ]] || die "run as the agent user, not root"
  local cmd=${1:-}; shift || true
  # Help and usage errors read nothing on the machine: answer before the layout guard.
  case "$cmd" in
    -h|--help|help|"") sed -n '2,35p' "$0" | sed 's/^# \{0,1\}//'; return 0 ;;
    name|info|setup) ;;
    workspace)
      cmd="workspace ${1:-}"; shift || true
      case "$cmd" in
        "workspace up"|"workspace down"|"workspace ls"|"workspace stats") ;;
        *) usage "usage: spillway-env workspace up|down|ls|stats (see spillway-env --help)" ;;
      esac ;;
    *) if renamed_command "$cmd"; then usage "'spillway-env $cmd' is now 'spillway-env workspace $cmd'"; fi
       usage "unknown command: $cmd (name, info, setup, workspace)" ;;
  esac
  case "$cmd" in
    "workspace ls"|"workspace stats") ;; # read none of them
    *) conf_warn "$SPILLWAY_LIMITS_FILE" "${CONF_KEYS[@]}" ;;
  esac
  # Commands that only read keep answering during a pending layout migration, so the
  # operator and the client do not lose sight of the workspaces meanwhile.
  local read_only=0
  case "$cmd" in name|info|"workspace ls"|"workspace stats") read_only=1 ;; esac
  if ! require_layout "$LAYOUT_VERSION"; then
    if (( read_only )); then
      log "WARNING: read-only command, continuing despite the layout message above"
    else
      exit "$LAYOUT_EXIT_CODE"
    fi
  fi
  case "$cmd" in
    name) cmd_name ;;
    info) cmd_info "$@" ;;
    setup) need_domain; cmd_setup "$@" ;;
    "workspace up") need_domain; cmd_up "$@" ;;
    "workspace down") need_domain; cmd_down "$@" ;;
    "workspace ls") cmd_ls "$@" ;;
    "workspace stats") cmd_stats "$@" ;;
  esac
}

if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then main "$@"; fi
