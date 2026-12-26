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
  export SPILLWAY_TEST_MODE=1 SPILLWAY_ALLOW_NON_ROOT=1
  export SPILLWAY_ETC="$BATS_TEST_TMPDIR/etc" SPILLWAY_MIGRATIONS_DIR="$BATS_TEST_TMPDIR/migrations"
  export SPILLWAY_MIGRATE_LOG="$BATS_TEST_TMPDIR/migrations.log" SPILLWAY_LOCK_DIR="$BATS_TEST_TMPDIR/run-spillway"
  LOCK_FILE="$SPILLWAY_LOCK_DIR/spillway-migrate.lock"
  export SPILLWAY_AGENT_USER=agent SPILLWAY_AGENT_HOME="$BATS_TEST_TMPDIR/agent-home" RUNUSER_LOG="$BATS_TEST_TMPDIR/runuser.log"
  mkdir -p "$SPILLWAY_ETC" "$SPILLWAY_MIGRATIONS_DIR" "$SPILLWAY_AGENT_HOME" "$BATS_TEST_TMPDIR/stub"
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
  cp "$BATS_TEST_DIRNAME/../migrations/0001-baseline.sh" "$SPILLWAY_MIGRATIONS_DIR/"
  cat > "$SPILLWAY_MIGRATIONS_DIR/0002-fake-agent.sh" <<'EOF'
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
  cat > "$SPILLWAY_MIGRATIONS_DIR/0003-fake-root.sh" <<'EOF'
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
  chmod +x "$SPILLWAY_MIGRATIONS_DIR"/*.sh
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
  [ ! -e "$SPILLWAY_AGENT_HOME/applied-0002" ]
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
  [ -e "$SPILLWAY_AGENT_HOME/applied-0002" ]   # ran as the agent (HOME forced to SPILLWAY_AGENT_HOME)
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
  [ ! -e "$SPILLWAY_AGENT_HOME/applied-0002" ]
}

@test "apply: a failing check stops everything before any change" {
  touch "$SPILLWAY_AGENT_HOME/blocker"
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
  [ -e "$SPILLWAY_AGENT_HOME/applied-0002" ]
  run bash "$SM" log
  [[ "$output" == *"end 3 FAILED"* ]]
}

@test "root only: SPILLWAY_ALLOW_NON_ROOT is needed to run as non-root under the test switch" {
  run env -u SPILLWAY_ALLOW_NON_ROOT bash "$SM" status
  [ "$status" -ne 0 ]
  [[ "$output" == *"root only"* ]]
}

@test "root only: SPILLWAY_ALLOW_NON_ROOT is ignored without the test switch" {
  run env -u SPILLWAY_TEST_MODE bash "$SM" status
  [ "$status" -ne 0 ]
  [[ "$output" == *"root only"* ]]
}

@test "root only: SPILLWAY_ALLOW_ROOT (the spillway-env switch) does not allow non-root" {
  run env -u SPILLWAY_ALLOW_NON_ROOT SPILLWAY_ALLOW_ROOT=1 bash "$SM" status
  [ "$status" -ne 0 ]
  [[ "$output" == *"root only"* ]]
}

@test "without the test switch, path overrides from the environment are ignored" {
  run env -u SPILLWAY_TEST_MODE SPILLWAY_FORCE_PATH=/evil SPILLWAY_AGENT_PATH=/evil \
    SPILLWAY_LOCK_DIR=/tmp/evil LOCK_FILE=/tmp/evil.lock SPILLWAY_AGENT_USER=evil \
    bash -c 'source "$1"; printf "%s\n" "$PATH" "$AGENT_PATH" "$SPILLWAY_ETC" "$MIGRATIONS_DIR" "$MIGRATE_LOG" "$LOCK_FILE" "$AGENT_USER"' _ "$SM"
  [ "$status" -eq 0 ]
  [ "${lines[0]}" = /usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin ]
  [ "${lines[1]}" = /usr/local/bin:/usr/bin:/bin ]
  [ "${lines[2]}" = /etc/spillway ]
  [ "${lines[3]}" = /usr/local/lib/spillway/migrations ]
  [ "${lines[4]}" = /var/log/spillway/migrations.log ]
  [ "${lines[5]}" = /run/spillway/spillway-migrate.lock ]
  [ "${lines[6]}" = spillway-agent ]
}

@test "apply: refuses when the lock is held by another process" {
  mkdir -m 755 "$SPILLWAY_LOCK_DIR"; : > "$LOCK_FILE"
  flock "$LOCK_FILE" -c 'sleep 10' & local holder=$!
  sleep 0.3
  run run_tty $'y\n' bash "$SM" apply
  [ "$status" -ne 0 ]
  [[ "$output" == *"another spillway-migrate"* ]]
  kill "$holder" 2>/dev/null || true
}

@test "lock: lives in its own 755 dir, created when missing" {
  [ ! -e "$SPILLWAY_LOCK_DIR" ]
  run run_tty $'n\n' bash "$SM" apply
  [ "$(stat -c %a "$SPILLWAY_LOCK_DIR")" = 755 ]
  [ -f "$SPILLWAY_LOCK_DIR/spillway-migrate.lock" ]
}

@test "lock: refuses a group/other-writable lock dir before changing anything" {
  mkdir "$SPILLWAY_LOCK_DIR"; chmod 1777 "$SPILLWAY_LOCK_DIR"
  run run_tty $'y\n' bash "$SM" apply
  [ "$status" -ne 0 ]
  [[ "$output" == *"not group/other-writable"* ]]
  [ "$(cat "$SPILLWAY_ETC/layout-version")" = "1" ]
  [ ! -e "$SPILLWAY_AGENT_HOME/applied-0002" ]
}

@test "lock: refuses a lock dir that is a symlink" {
  mkdir -m 755 "$BATS_TEST_TMPDIR/elsewhere"; ln -s "$BATS_TEST_TMPDIR/elsewhere" "$SPILLWAY_LOCK_DIR"
  run run_tty $'y\n' bash "$SM" apply
  [ "$status" -ne 0 ]
  [[ "$output" == *"refusing"* ]]
  [ ! -e "$BATS_TEST_TMPDIR/elsewhere/spillway-migrate.lock" ]
}

@test "the layout version is written atomically (new file moved in place, 644, no temp left)" {
  # The link keeps the first file: its inode number, once free, could be given to the next one.
  local before="$BATS_TEST_TMPDIR/layout-version.before"
  ln "$SPILLWAY_ETC/layout-version" "$before"
  run run_tty $'y\n' bash "$SM" apply
  [ "$status" -eq 0 ]
  [ "$(cat "$SPILLWAY_ETC/layout-version")" = "3" ]
  [ ! "$SPILLWAY_ETC/layout-version" -ef "$before" ]
  [ "$(stat -c %a "$SPILLWAY_ETC/layout-version")" = 644 ]
  run ls -A "$SPILLWAY_ETC"
  [[ "$output" != *".tmp"* ]]
}

# agent_path_without <cmd> -> a dir with the usual tools of a migration, minus <cmd>
agent_path_without() {
  local d="$BATS_TEST_TMPDIR/agent-path" c
  mkdir -p "$d"
  for c in bash env git find sed id readlink install mv basename date; do
    [ "$c" = "$1" ] || ln -sf "$(command -v "$c")" "$d/$c"
  done
  printf '%s\n' "$d"
}

@test "check: refuses a pending migration whose dependency (python3) is missing, nothing applied" {
  rm "$SPILLWAY_MIGRATIONS_DIR/0002-fake-agent.sh" "$SPILLWAY_MIGRATIONS_DIR/0003-fake-root.sh"
  cp "$BATS_TEST_DIRNAME/../migrations/0002-project-folders.sh" "$SPILLWAY_MIGRATIONS_DIR/"
  export SPILLWAY_AGENT_PATH; SPILLWAY_AGENT_PATH=$(agent_path_without python3)
  run bash "$SM" check
  [ "$status" -ne 0 ]
  [[ "$output" == *"0002-project-folders.sh needs missing command(s): python3"* ]]
  run run_tty $'y\n' bash "$SM" apply
  [ "$status" -ne 0 ]
  [[ "$output" == *"missing command(s): python3"* ]]
  [[ "$output" != *"Apply "* ]]   # refused before the confirmation
  [ "$(cat "$SPILLWAY_ETC/layout-version")" = "1" ]
  run bash "$SM" log
  [[ "$output" != *"start 2"* ]]
}

@test "check: passes when the dependencies are present, and runs the preconditions" {
  run bash "$SM" check
  [ "$status" -eq 0 ]
  [[ "$output" == *"all checks passed"* ]]
  touch "$SPILLWAY_AGENT_HOME/blocker"
  run bash "$SM" check
  [ "$status" -ne 0 ]
  [[ "$output" == *"preconditions of 0002-fake-agent.sh failed"* ]]
}

@test "plan: migration 0002 announces the restarts and the project hooks run as the agent" {
  rm "$SPILLWAY_MIGRATIONS_DIR/0002-fake-agent.sh" "$SPILLWAY_MIGRATIONS_DIR/0003-fake-root.sh"
  cp "$BATS_TEST_DIRNAME/../migrations/0002-project-folders.sh" "$SPILLWAY_MIGRATIONS_DIR/"
  # v1 fixture in the agent home: one clone, one worktree with a live environment
  git init -q -b main "$SPILLWAY_AGENT_HOME/repos/github/owner/proj"
  git -C "$SPILLWAY_AGENT_HOME/repos/github/owner/proj" -c user.name=t -c user.email=t@t commit -q --allow-empty -m init
  git -C "$SPILLWAY_AGENT_HOME/repos/github/owner/proj" worktree add -q -b wa "$SPILLWAY_AGENT_HOME/worktrees/proj/wa"
  mkdir -p "$SPILLWAY_AGENT_HOME/.local/state/spillway/envs"
  printf 'REPO=%s\nWORKTREE=%s\nHOST=wa.dev.example.com\n' "$SPILLWAY_AGENT_HOME/repos/github/owner/proj" \
    "$SPILLWAY_AGENT_HOME/worktrees/proj/wa" > "$SPILLWAY_AGENT_HOME/.local/state/spillway/envs/wa.env"
  run bash "$SM" plan
  [ "$status" -eq 0 ]
  [[ "$output" == *"restart wa"* ]]
  [[ "$output" == *"1 live environment(s) whose worktree moves will be restarted"* ]]
  [[ "$output" == *".spillway/env.sh up hook (code from the project's repository"*"runs as $(id -un)"* ]]
  [ -d "$SPILLWAY_AGENT_HOME/repos/github/owner/proj" ]   # plan changed nothing
}

# --- What runs for the agent stays off root's terminal -----------------------

# probe_migration <run-as>: its apply reports what it can reach
probe_migration() {
  cat > "$SPILLWAY_MIGRATIONS_DIR/0004-probe.sh" <<EOF
#!/usr/bin/env bash
# run-as: $1
set -euo pipefail
[[ "\${1:-}" == apply ]] || exit 0
if (: > /dev/tty) 2>/dev/null; then echo "terminal: reachable"; else echo "terminal: none"; fi
if [[ -t 0 ]]; then echo "stdin: terminal"; else echo "stdin: other"; fi
printf 'raw: a\033[2Jb\rc\302\2332Jd \342\206\222\n'
EOF
  printf '3\n' > "$SPILLWAY_ETC/layout-version"
}

@test "apply: an agent migration has no terminal, no input and no control characters" {
  probe_migration agent
  run run_tty $'y\n' bash "$SM" apply
  [ "$status" -eq 0 ]
  [[ "$output" == *"terminal: none"* && "$output" == *"stdin: other"* ]]
  grep -qx 'raw: a\[2Jbc2Jd →' "$SPILLWAY_MIGRATE_LOG"
}

@test "apply: a root migration has no controlling terminal and its output is filtered" {
  probe_migration root
  run run_tty $'y\n' bash "$SM" apply
  [ "$status" -eq 0 ]
  [[ "$output" == *"terminal: none"* ]]
  grep -qx 'raw: a\[2Jbc2Jd →' "$SPILLWAY_MIGRATE_LOG"
}

@test "apply: Ctrl-C stops the running migration and keeps the version" {
  cat > "$SPILLWAY_MIGRATIONS_DIR/0004-slow.sh" <<'EOF'
#!/usr/bin/env bash
# run-as: agent
[[ "${1:-}" == apply ]] || exit 0
echo "slow: started"
sleep 5
touch "$HOME/slow-finished"
EOF
  printf '3\n' > "$SPILLWAY_ETC/layout-version"
  run python3 - bash "$SM" apply <<'PY'
import os, pty, sys
pid, fd = pty.fork()
if pid == 0:
    os.execvp(sys.argv[1], sys.argv[1:])
os.write(fd, b"y\n")
out, sent = b"", False
while True:
    try:
        chunk = os.read(fd, 4096)
    except OSError:
        break
    if not chunk:
        break
    out += chunk
    if not sent and b"slow: started\r\n" in out:
        os.write(fd, b"\x03")
        sent = True
_, status = os.waitpid(pid, 0)
sys.stdout.buffer.write(out)
sys.exit(0 if sent and os.waitstatus_to_exitcode(status) != 0 else 1)
PY
  [ "$status" -eq 0 ]
  sleep 6
  [ ! -e "$SPILLWAY_AGENT_HOME/slow-finished" ]
  [ "$(cat "$SPILLWAY_ETC/layout-version")" = "3" ]
}

@test "detached: does not wait for what the command left running" {
  # The fd 3 of bats is closed for the command, so only the output pipe is left open.
  SECONDS=0
  run timeout 30 bash -c 'source "$1"; detached bash -c "sleep 15 & echo done"' _ "$SM"
  [ "$status" -eq 0 ]
  [[ "$output" == done ]]
  ((SECONDS < 10))
}
