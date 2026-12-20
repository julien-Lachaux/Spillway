#!/usr/bin/env bats
# Tests for bin/spillway-migrate.sh on throwaway prefixes: status/plan/apply/log,
# ordering, version written after each step, stop on failing check/apply, TTY
# requirement, root-only, lock. runuser is stubbed; the TTY is simulated with a pty.

bats_require_minimum_version 1.5.0

# run_tty <input> <cmd...> — run cmd on a pseudo-TTY, feed it <input>, return its exit code
run_tty() {
  python3 - "$@" <<'PY'
import os, pty, sys
inp, cmd = sys.argv[1].encode(), sys.argv[2:]
pid, fd = pty.fork()
if pid == 0:
    os.execvp(cmd[0], cmd)
try:
    os.write(fd, inp)
except OSError:
    pass
out = b""
try:
    while True:
        chunk = os.read(fd, 4096)
        if not chunk:
            break
        out += chunk
except OSError:
    pass
_, status = os.waitpid(pid, 0)
sys.stdout.buffer.write(out)
sys.exit(os.waitstatus_to_exitcode(status))
PY
}

setup() {
  export SPILLWAY_ALLOW_ROOT=1
  export SPILLWAY_ETC="$BATS_TEST_TMPDIR/etc" MIGRATIONS_DIR="$BATS_TEST_TMPDIR/migrations"
  export MIGRATE_LOG="$BATS_TEST_TMPDIR/migrations.log" LOCK_FILE="$BATS_TEST_TMPDIR/migrate.lock"
  export AGENT_USER=agent AGENT_HOME="$BATS_TEST_TMPDIR/agent-home" RUNUSER_LOG="$BATS_TEST_TMPDIR/runuser.log"
  mkdir -p "$SPILLWAY_ETC" "$MIGRATIONS_DIR" "$AGENT_HOME" "$BATS_TEST_TMPDIR/stub"
  # Stub runuser: log the call, drop "-u <user>" and "--", exec the rest.
  cat > "$BATS_TEST_TMPDIR/stub/runuser" <<'EOF'
#!/bin/sh
echo "runuser $*" >> "$RUNUSER_LOG"
while [ $# -gt 0 ]; do
  case "$1" in
    -u) shift 2 ;;
    --) shift; break ;;
    *) break ;;
  esac
done
exec "$@"
EOF
  chmod +x "$BATS_TEST_TMPDIR/stub/runuser"
  export SPILLWAY_FORCE_PATH="$BATS_TEST_TMPDIR/stub:$PATH"
  cp "$BATS_TEST_DIRNAME/../migrations/0001-baseline.sh" "$MIGRATIONS_DIR/"
  cat > "$MIGRATIONS_DIR/0002-fake-agent.sh" <<'EOF'
#!/usr/bin/env bash
# run-as: agent
set -euo pipefail
case "${1:-}" in
  plan)  printf 'mv %s %s\n' "$HOME/old" "$HOME/new" ;;
  check) [[ ! -e "$HOME/blocker" ]] || { echo "blocked by $HOME/blocker" >&2; exit 1; } ;;
  apply) printf 'mv %s %s\n' "$HOME/old" "$HOME/new"; touch "$HOME/applied-0002" ;;
  *) exit 2 ;;
esac
EOF
  cat > "$MIGRATIONS_DIR/0003-fake-root.sh" <<'EOF'
#!/usr/bin/env bash
# run-as: root
set -euo pipefail
case "${1:-}" in
  plan)  printf 'rewrite %s\n' "$SPILLWAY_ETC/fake" ;;
  check) : ;;
  apply) [[ ! -e "$SPILLWAY_ETC/fail-0003" ]] || { echo "0003 fails on request" >&2; exit 1; }
         printf 'rewrite %s\n' "$SPILLWAY_ETC/fake"; touch "$SPILLWAY_ETC/applied-0003" ;;
  *) exit 2 ;;
esac
EOF
  chmod +x "$MIGRATIONS_DIR"/*.sh
  SM="$BATS_TEST_DIRNAME/../bin/spillway-migrate.sh"
  printf '1\n' > "$SPILLWAY_ETC/layout-version"
}

@test "status: current version, expected version, pending migrations" {
  run bash "$SM" status
  [ "$status" -eq 0 ]
  [[ "$output" == *"layout version: 1 (tools expect v3)"* ]]
  [[ "$output" == *"0002-fake-agent.sh"* && "$output" == *"0003-fake-root.sh"* ]]
}

@test "status: up to date when nothing is pending" {
  printf '3\n' > "$SPILLWAY_ETC/layout-version"
  run bash "$SM" status
  [ "$status" -eq 0 ]
  [[ "$output" == *"up to date"* ]]
}

@test "plan: plans every pending migration in order and changes nothing" {
  run bash "$SM" plan
  [ "$status" -eq 0 ]
  [[ "$output" == *"== 0002-fake-agent.sh =="* && "$output" == *"== 0003-fake-root.sh =="* ]]
  [ "$(cat "$SPILLWAY_ETC/layout-version")" = "1" ]
  [ ! -e "$AGENT_HOME/applied-0002" ]
}

@test "apply: refused without a TTY" {
  run bash -c "bash '$SM' apply </dev/null"
  [ "$status" -ne 0 ]
  [[ "$output" == *"TTY"* ]]
  [ "$(cat "$SPILLWAY_ETC/layout-version")" = "1" ]
}

@test "apply: checks, confirms, applies in order, writes each version, journals" {
  run run_tty $'y\n' bash "$SM" apply
  [ "$status" -eq 0 ]
  [ "$(cat "$SPILLWAY_ETC/layout-version")" = "3" ]
  [ -e "$AGENT_HOME/applied-0002" ]   # ran as the agent (HOME forced to AGENT_HOME)
  [ -e "$SPILLWAY_ETC/applied-0003" ]
  grep -q 'runuser -u agent' "$RUNUSER_LOG"
  run bash "$SM" log
  [[ "$output" == *"start 2 0002-fake-agent.sh"* ]]
  [[ "$output" == *"end 3 ok (layout v3)"* ]]
}

@test "apply: answering N aborts with nothing changed" {
  run run_tty $'n\n' bash "$SM" apply
  [ "$status" -ne 0 ]
  [ "$(cat "$SPILLWAY_ETC/layout-version")" = "1" ]
  [ ! -e "$AGENT_HOME/applied-0002" ]
}

@test "apply: a failing check stops everything before any change" {
  touch "$AGENT_HOME/blocker"
  run run_tty $'y\n' bash "$SM" apply
  [ "$status" -ne 0 ]
  [ "$(cat "$SPILLWAY_ETC/layout-version")" = "1" ]
  [ ! -e "$SPILLWAY_ETC/applied-0003" ]
}

@test "apply: a failing migration leaves the machine at the last good version" {
  touch "$SPILLWAY_ETC/fail-0003"
  run run_tty $'y\n' bash "$SM" apply
  [ "$status" -ne 0 ]
  [ "$(cat "$SPILLWAY_ETC/layout-version")" = "2" ]
  [ -e "$AGENT_HOME/applied-0002" ]
  run bash "$SM" log
  [[ "$output" == *"end 3 FAILED"* ]]
}

@test "root only (SPILLWAY_ALLOW_ROOT is the CI switch)" {
  run env -u SPILLWAY_ALLOW_ROOT bash "$SM" status
  [ "$status" -ne 0 ]
  [[ "$output" == *"root only"* ]]
}

@test "apply: refuses when the lock is held by another process" {
  : > "$LOCK_FILE"
  flock "$LOCK_FILE" -c 'sleep 10' & local holder=$!
  sleep 0.3
  run run_tty $'y\n' bash "$SM" apply
  [ "$status" -ne 0 ]
  [[ "$output" == *"another spillway-migrate"* ]]
  kill "$holder" 2>/dev/null || true
}
