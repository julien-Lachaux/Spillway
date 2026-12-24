#!/usr/bin/env bash
# spillway-migrate: apply pending layout migrations on this machine. Root only.
#
#   spillway-migrate status    current version, expected version, pending migrations
#   spillway-migrate plan      plan of every pending migration, changes nothing
#   spillway-migrate check     dependencies and preconditions of every pending migration
#   spillway-migrate apply     check, plan, confirmation, apply, journal (needs a TTY)
#   spillway-migrate log       migration journal
#
# The layout version lives in /etc/spillway/layout-version (root-owned, agents can
# read it). Migrations are /usr/local/lib/spillway/migrations/NNNN-<name>.sh, each
# taking the machine from NNNN-1 to NNNN, with a plan|check|apply subcommand, a
# "# run-as: root|agent" header and a "# requires: <command>..." header. Migrations
# run with a clean environment (agent ones via runuser), in a session without this terminal
# and with their output stripped of control characters. apply is interactive only:
# there is no --yes, so agents cannot migrate unattended. The version is written
# after each successful migration, so a failure leaves the machine at the last
# good version. The lock is /run/spillway/spillway-migrate.lock (root-owned 755 dir).
#
# Test switch: SPILLWAY_TEST_MODE=1 (bats only) is the only way to override paths
# (SPILLWAY_FORCE_PATH, _AGENT_PATH, _ETC, _MIGRATIONS_DIR, _MIGRATE_LOG, _LOCK_DIR,
# _AGENT_USER, _AGENT_HOME, each prefixed with SPILLWAY) and to run as non-root
# (SPILLWAY_ALLOW_NON_ROOT=1). Without it every value is a fixed root-owned default
# and the environment is ignored.
set -euo pipefail

SYSTEM_PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin
TEST_MODE=0; [[ "${SPILLWAY_TEST_MODE:-}" == 1 ]] && TEST_MODE=1
# setting <var> <default> -> the variable's value in test mode, the default otherwise
setting() {
  local v=""
  if (( TEST_MODE )); then v=${!1:-}; fi
  printf '%s\n' "${v:-$2}"
}
# Root script: force a system PATH (a plain su keeps the caller's PATH).
PATH=$(setting SPILLWAY_FORCE_PATH "$SYSTEM_PATH")
AGENT_PATH=$(setting SPILLWAY_AGENT_PATH /usr/local/bin:/usr/bin:/bin)
SPILLWAY_ETC=$(setting SPILLWAY_ETC /etc/spillway)
MIGRATIONS_DIR=$(setting SPILLWAY_MIGRATIONS_DIR /usr/local/lib/spillway/migrations)
MIGRATE_LOG=$(setting SPILLWAY_MIGRATE_LOG /var/log/spillway/migrations.log)
LOCK_DIR=$(setting SPILLWAY_LOCK_DIR /run/spillway)
LOCK_FILE="$LOCK_DIR/spillway-migrate.lock"
AGENT_USER=$(setting SPILLWAY_AGENT_USER spillway-agent)
AGENT_HOME=$(setting SPILLWAY_AGENT_HOME "$(getent passwd "$AGENT_USER" | cut -d: -f6 || true)")
LAYOUT_FILE="$SPILLWAY_ETC/layout-version"
# Owner the lock dir must have: root (uid 0); the test user under the test switch.
LOCK_DIR_UID=0; (( TEST_MODE )) && LOCK_DIR_UID=$EUID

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

run_as_of() { sed -n 's/^# run-as:[[:space:]]*//p' "$1" | head -n1; }

# printable: stdin to stdout without the control characters a terminal would act on (C0 but
# tab and newline, DEL, C1). Unbuffered, so a prompt shows. It outlives a Ctrl-C to print the end.
# With --watch, the first line is a process id: once that process is over, what is already there is
# printed and the reading stops, even if something it left behind still holds the pipe.
printable() {
  perl -e '$SIG{INT} = $SIG{TERM} = $SIG{HUP} = "IGNORE"; $| = 1; my ($held, $watch, $end) = ("", "", 0);
    if (@ARGV) { while (sysread(STDIN, my $c, 1)) { last if $c eq "\n"; $watch .= $c } }
    while (1) {
      if ($watch && !$end) {
        my $stat = "";
        if (open(my $f, "<", "/proc/$watch/stat")) { $stat = <$f> // "" }
        $end = time + 2 if $stat !~ /\) [^ZX]/;
      }
      my $ready = "";
      vec($ready, 0, 1) = 1;
      if (select($ready, undef, undef, $watch ? 0.2 : undef) <= 0) { last if $end; next }
      last unless sysread(STDIN, my $in, 4096);
      local $_ = $held . $in;
      tr/\x00-\x08\x0b-\x1f\x7f//d;
      1 while s/\xc2[\x80-\x9f]//g;
      $held = s/\xc2\z// ? "\xc2" : "";
      print;
      last if $end && time >= $end;
    }' -- "$@"
}

# detached <command>...: run it in a session of its own, so that nothing it starts can open
# this terminal, with its output filtered. It keeps the caller's stdin; signals are passed on.
# It returns when the command does: what the command left running is not waited for, nor stopped.
detached() {
  {
    {
      printf '%s\n' "$BASHPID"
      setsid "$@" <&3 3<&- 2>&1 &
      local pid=$! status=0
      trap 'kill -TERM -- "-$pid" 2>/dev/null' INT TERM HUP
      wait "$pid" || status=$?
      # A signal ends wait early: wait again for the real end.
      while kill -0 "$pid" 2>/dev/null; do status=0; wait "$pid" || status=$?; done
      exit "$status"
    } 3<&0
  } | printable --watch
}

# run_migration <file> <subcommand>: honors the "# run-as:" header, with a clean environment,
# off root's terminal. A root migration keeps stdin for its questions (it gives its own agent
# part /dev/null); an agent one gets none.
run_migration() {
  local file=$1 sub=$2 run_as
  run_as=$(run_as_of "$file")
  case "$run_as" in
    agent) detached runuser -u "$AGENT_USER" -- env -i HOME="$AGENT_HOME" PATH="$AGENT_PATH" \
      bash "$file" "$sub" </dev/null ;;
    # The names without a prefix are those the frozen migrations 0002 and 0003 read.
    root|"") detached env -i HOME=/root PATH="$PATH" SPILLWAY_ETC="$SPILLWAY_ETC" \
      SPILLWAY_AGENT_USER="$AGENT_USER" SPILLWAY_AGENT_HOME="$AGENT_HOME" SPILLWAY_AGENT_PATH="$AGENT_PATH" \
      AGENT_USER="$AGENT_USER" AGENT_HOME="$AGENT_HOME" AGENT_PATH="$AGENT_PATH" bash "$file" "$sub" ;;
    *) die "invalid run-as header in $(basename "$file"): '$run_as'" ;;
  esac
}

# missing_commands <file> -> the commands of its "# requires:" header (plus runuser
# for agent migrations) not found in the PATH the migration will run with
missing_commands() {
  local file=$1 path=$PATH c
  local -a cmds
  read -ra cmds <<< "$(sed -n 's/^# requires:[[:space:]]*//p' "$file" | head -n1)"
  if [[ "$(run_as_of "$file")" == agent ]]; then
    path=$AGENT_PATH
    command -v runuser >/dev/null || printf 'runuser\n'
  fi
  for c in bash "${cmds[@]}"; do
    ( PATH=$path; command -v "$c" >/dev/null ) || printf '%s\n' "$c"
  done
}

# preflight <file>... -> dependencies, then preconditions; dies before any change
preflight() {
  local f missing
  for f in "$@"; do
    missing=$(missing_commands "$f" | sort -u | tr '\n' ' ')
    [[ -z "$missing" ]] || die "$(basename "$f") needs missing command(s): ${missing% }; nothing applied"
  done
  for f in "$@"; do
    log "check $(basename "$f")"
    run_migration "$f" check || die "preconditions of $(basename "$f") failed; nothing applied"
  done
}

journal() { # one line, timestamped, with the operator who ran the migration
  printf '[%s] %s %s\n' "$(date -u +%FT%TZ)" "${SUDO_USER:-${LOGNAME:-unknown}}" "$*" >> "$MIGRATE_LOG"
}

# write_version <n>: atomic (temporary file in the same folder, then mv), world-readable
write_version() {
  local tmp
  tmp=$(mktemp "$LAYOUT_FILE.tmp.XXXXXX")
  printf '%s\n' "$1" > "$tmp"
  chmod 644 "$tmp"
  mv -f "$tmp" "$LAYOUT_FILE"
}

# lock_dir_ok -> 0 when LOCK_DIR is a real directory owned by LOCK_DIR_UID and not
# writable by group or others (the agent must not be able to plant or swap the lock)
lock_dir_ok() {
  [[ -d "$LOCK_DIR" && ! -L "$LOCK_DIR" ]] || return 1
  [[ "$(stat -c %u "$LOCK_DIR")" == "$LOCK_DIR_UID" ]] || return 1
  (( (8#$(stat -c %a "$LOCK_DIR") & 8#022) == 0 ))
}

acquire_lock() {
  if [[ ! -e "$LOCK_DIR" && ! -L "$LOCK_DIR" ]]; then
    mkdir -m 755 "$LOCK_DIR"
  fi
  lock_dir_ok || die "$LOCK_DIR must be a directory owned by uid $LOCK_DIR_UID and not group/other-writable; refusing"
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
  # Checks first: stop before changing anything if a dependency or a precondition fails.
  preflight "${pending[@]}"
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

cmd_check() {
  local pending
  mapfile -t pending < <(pending_migrations)
  if (( ${#pending[@]} == 0 )); then log "up to date, nothing to check"; return 0; fi
  preflight "${pending[@]}"
  log "all checks passed"
}

cmd_log() {
  if [[ -f "$MIGRATE_LOG" ]]; then cat "$MIGRATE_LOG"; else echo "(no journal yet: $MIGRATE_LOG)"; fi
}

main() {
  [[ $EUID -eq 0 ]] || { (( TEST_MODE )) && [[ "${SPILLWAY_ALLOW_NON_ROOT:-}" == 1 ]]; } || die "root only"
  [[ -n "$AGENT_HOME" && "$AGENT_HOME" == /* ]] || die "cannot find the home of the agent user '$AGENT_USER'"
  install -d -m 755 "$SPILLWAY_ETC" "$(dirname "$MIGRATE_LOG")"
  # Agents must be able to read layout-version (and environment.conf): the directory
  # stays root-owned but traversable, the files world-readable.
  chmod 755 "$SPILLWAY_ETC"
  local cmd=${1:-}; shift || true
  case "$cmd" in
    status) cmd_status ;;
    plan) cmd_plan ;;
    check) cmd_check ;;
    apply) cmd_apply ;;
    log) cmd_log ;;
    -h|--help|help|"") sed -n '2,24p' "$0" | sed 's/^# \{0,1\}//' ;;
    *) die "unknown command: $cmd (status, plan, check, apply, log)" ;;
  esac
}

if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then main "$@"; fi
