#!/usr/bin/env bash
# spillway-migrate: apply pending layout migrations on this machine. Root only.
#
#   spillway-migrate status    current version, expected version, pending migrations
#   spillway-migrate plan      plan of every pending migration, changes nothing
#   spillway-migrate apply     plan, checks, confirmation, apply, journal (needs a TTY)
#   spillway-migrate log       migration journal
#
# The layout version lives in /etc/spillway/layout-version (root-owned, agents can
# read it). Migrations are /usr/local/lib/spillway/migrations/NNNN-<name>.sh, each
# taking the machine from NNNN-1 to NNNN, with a plan|check|apply subcommand and a
# "# run-as: root|agent" header. Agent migrations run via runuser with a clean
# environment. apply is interactive only: there is no --yes, so agents cannot
# migrate unattended. The version is written after each successful migration, so
# a failure leaves the machine at the last good version.
set -euo pipefail
# Root script: force a system PATH (a plain su keeps the caller's PATH).
PATH="${SPILLWAY_FORCE_PATH:-/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin}"

SPILLWAY_ETC="${SPILLWAY_ETC:-/etc/spillway}"
MIGRATIONS_DIR="${MIGRATIONS_DIR:-/usr/local/lib/spillway/migrations}"
MIGRATE_LOG="${MIGRATE_LOG:-/var/log/spillway/migrations.log}"
LOCK_FILE="${LOCK_FILE:-/run/lock/spillway-migrate.lock}"
AGENT_USER="${AGENT_USER:-spillway-agent}"
AGENT_HOME="${AGENT_HOME:-$(getent passwd "$AGENT_USER" | cut -d: -f6)}"
LAYOUT_FILE="$SPILLWAY_ETC/layout-version"

log() { printf '[spillway-migrate] %s\n' "$*" >&2; }
die() { printf '[spillway-migrate] ERROR: %s\n' "$*" >&2; exit 1; }

current_version() { # raw file content, empty when missing or not an integer
  local v
  v=$(cat "$LAYOUT_FILE" 2>/dev/null || true)
  [[ "$v" =~ ^[0-9]+$ ]] || v=""
  printf '%s\n' "$v"
}

expected_version() { # highest NNNN among the installed migrations
  local best=0 f base n
  shopt -s nullglob
  for f in "$MIGRATIONS_DIR"/[0-9][0-9][0-9][0-9]-*.sh; do
    base=$(basename "$f"); n=$((10#${base:0:4}))
    (( n > best )) && best=$n
  done
  shopt -u nullglob
  printf '%s\n' "$best"
}

pending_migrations() { # one file per line, in numeric order
  local cur f base n
  cur=$(current_version); cur=${cur:-0}
  shopt -s nullglob
  for f in "$MIGRATIONS_DIR"/[0-9][0-9][0-9][0-9]-*.sh; do
    base=$(basename "$f"); n=$((10#${base:0:4}))
    (( n > cur )) && printf '%s\n' "$f"
  done
  shopt -u nullglob
}

run_migration() { # <file> <subcommand> — honors the "# run-as:" header
  local file=$1 sub=$2 run_as
  run_as=$(sed -n 's/^# run-as:[[:space:]]*//p' "$file" | head -n1)
  case "$run_as" in
    agent) runuser -u "$AGENT_USER" -- env -i HOME="$AGENT_HOME" PATH=/usr/local/bin:/usr/bin:/bin bash "$file" "$sub" ;;
    root|"") bash "$file" "$sub" ;;
    *) die "invalid run-as header in $(basename "$file"): '$run_as'" ;;
  esac
}

journal() { # one line, timestamped, with the operator who ran the migration
  printf '[%s] %s %s\n' "$(date -u +%FT%TZ)" "${SUDO_USER:-${LOGNAME:-unknown}}" "$*" >> "$MIGRATE_LOG"
}

write_version() { printf '%s\n' "$1" > "$LAYOUT_FILE"; }

acquire_lock() {
  exec 9>"$LOCK_FILE"
  flock -n 9 || die "another spillway-migrate holds $LOCK_FILE"
}

cmd_status() {
  local cur exp pending f
  cur=$(current_version); [[ -n "$cur" ]] || cur=unknown
  exp=$(expected_version)
  printf 'layout version: %s (tools expect v%s)\n' "$cur" "$exp"
  pending=$(pending_migrations)
  if [[ -z "$pending" ]]; then
    printf 'up to date\n'
  else
    printf 'pending migrations:\n'
    while IFS= read -r f; do printf '  %s\n' "$(basename "$f")"; done <<< "$pending"
  fi
}

cmd_plan() {
  local pending f
  pending=$(pending_migrations)
  if [[ -z "$pending" ]]; then log "up to date (layout v$(current_version))"; return 0; fi
  while IFS= read -r f; do
    printf '== %s ==\n' "$(basename "$f")"
    run_migration "$f" plan
  done <<< "$pending"
}

apply_one() { # <file> — apply, journal every line, write the new version on success
  local file=$1 n base
  base=$(basename "$file"); n=$((10#${base:0:4}))
  journal "start $n $base"
  if run_migration "$file" apply 2>&1 | tee -a "$MIGRATE_LOG"; then
    write_version "$n"
    journal "end $n ok (layout v$n)"
    log "applied $base: layout v$n"
  else
    journal "end $n FAILED"
    die "migration $base failed; the machine stays at v$(current_version) (last good version). Journal: $MIGRATE_LOG"
  fi
}

cmd_apply() {
  [[ -t 0 ]] || die "apply needs a TTY for the confirmation (no --yes on purpose: agents must not migrate unattended)"
  acquire_lock
  local pending f answer
  mapfile -t pending < <(pending_migrations)
  if (( ${#pending[@]} == 0 )); then log "up to date, nothing to apply"; return 0; fi
  # Checks first: stop before changing anything if one migration's preconditions fail.
  for f in "${pending[@]}"; do
    log "check $(basename "$f")"
    run_migration "$f" check || die "preconditions of $(basename "$f") failed; nothing applied"
  done
  log "plan:"
  for f in "${pending[@]}"; do
    printf '== %s ==\n' "$(basename "$f")"
    run_migration "$f" plan
  done
  read -rp "Apply ${#pending[@]} migration(s)? [y/N] " answer
  [[ "$answer" == [yY] ]] || die "aborted, nothing changed"
  for f in "${pending[@]}"; do apply_one "$f"; done
  log "done: layout v$(current_version)"
}

cmd_log() {
  if [[ -f "$MIGRATE_LOG" ]]; then cat "$MIGRATE_LOG"; else echo "(no journal yet: $MIGRATE_LOG)"; fi
}

main() {
  [[ $EUID -eq 0 || "${SPILLWAY_ALLOW_ROOT:-}" == 1 ]] || die "root only"
  install -d -m 755 "$SPILLWAY_ETC" "$(dirname "$LOCK_FILE")" "$(dirname "$MIGRATE_LOG")"
  # Agents must be able to read layout-version (and environment.conf): the directory
  # stays root-owned but traversable, the files world-readable.
  chmod 755 "$SPILLWAY_ETC"
  local cmd=${1:-}; shift || true
  case "$cmd" in
    status) cmd_status ;;
    plan) cmd_plan ;;
    apply) cmd_apply ;;
    log) cmd_log ;;
    -h|--help|help|"") sed -n '2,15p' "$0" | sed 's/^# \{0,1\}//' ;;
    *) die "unknown command: $cmd (status, plan, apply, log)" ;;
  esac
}

if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then main "$@"; fi
