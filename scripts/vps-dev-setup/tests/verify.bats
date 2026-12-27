#!/usr/bin/env bats
# Tests for the verify/ scripts that can run with fakes: the settings checks of
# verify-access.sh and its run queue checks (stub ssh, real runq-gate) and verify-workspaces.sh against the real spillway-env.sh
# (stub podman and curl).

bats_require_minimum_version 1.5.0

setup() {
  STUB="$BATS_TEST_TMPDIR/stub"; mkdir -p "$STUB"
  export HOME="$BATS_TEST_TMPDIR/home"; mkdir -p "$HOME"
  export PATH="$STUB:$PATH" SPILLWAY_HOST=dev-server-1
}

@test "the client checks stop at once without SPILLWAY_HOST, and name it" {
  printf '#!/bin/sh\ntouch "$HOME/called"\n' > "$STUB/ssh"; chmod +x "$STUB/ssh"
  local s
  for s in access http podman; do
    SPILLWAY_DEV_DOMAIN=dev.example.com run env -u SPILLWAY_HOST bash "$BATS_TEST_DIRNAME/../verify/verify-$s.sh"
    [ "$status" -ne 0 ]; [[ "$output" == *"set SPILLWAY_HOST"* ]]
  done
  [ ! -e "$HOME/called" ]
}

access_setup() { # stub ssh: only runs the checks on /etc/spillway, on a temporary copy
  export FAKE_ETC="$BATS_TEST_TMPDIR/etc"; mkdir -p "$FAKE_ETC"
  cat > "$STUB/ssh" <<'STUBEOF'
#!/bin/bash
cmd=${*: -1}
case "$cmd" in *"/etc/spillway"*) exec bash -c "${cmd//\/etc\/spillway/$FAKE_ETC}" ;; *) exit 1 ;; esac
STUBEOF
  chmod +x "$STUB/ssh"
  A="$BATS_TEST_DIRNAME/../verify/verify-access.sh"
}

@test "verify-access: settings readable but not writable, both keys present" {
  [ "$EUID" -ne 0 ] || skip "root writes everywhere"
  access_setup
  printf 'SPILLWAY_ENV_NAME=dev-server-1\nSPILLWAY_MAX_WORKSPACES=4\n' > "$FAKE_ETC/environment.conf"
  chmod 444 "$FAKE_ETC/environment.conf"; chmod 555 "$FAKE_ETC"
  run bash "$A"
  chmod 755 "$FAKE_ETC"
  [ "$(grep -cE '^PASS  (/etc/spillway|environment.conf)' <<< "$output")" -eq 4 ]
}

@test "verify-access: a role written after a space is seen" {
  access_setup
  printf 'SPILLWAY_ROLES=runner, dev\n' > "$FAKE_ETC/environment.conf"
  run bash "$A"
  [[ "$output" == *"HTTPS redirected to Traefik"* ]]; [[ "$output" != *"HTTPS closed"* ]]
}

@test "verify-access: writable or incomplete settings fail" {
  [ "$EUID" -ne 0 ] || skip "root writes everywhere"
  access_setup
  printf 'SPILLWAY_MAX_WORKSPACES=many\n' > "$FAKE_ETC/environment.conf"
  run bash "$A"
  [ "$status" -ne 0 ]
  [ "$(grep -cE '^FAIL  (/etc/spillway|environment.conf)' <<< "$output")" -eq 4 ]
}

@test "verify-workspaces: drives spillway-env workspace with the new hook and names" {
  export SPILLWAY_LIMITS_FILE="$BATS_TEST_TMPDIR/limits" SPILLWAY_LAYOUT_VERSION_FILE="$BATS_TEST_TMPDIR/lv"
  export SPILLWAY_MIGRATE_LOCK_FILE="$BATS_TEST_TMPDIR/lock" PODMAN_LOG="$BATS_TEST_TMPDIR/podman.log"
  unset SPILLWAY_DEV_DOMAIN SPILLWAY_ROOT
  echo SPILLWAY_DEV_DOMAIN=dev.example.com > "$SPILLWAY_LIMITS_FILE"; echo 6 > "$SPILLWAY_LAYOUT_VERSION_FILE"
  printf '#!/bin/sh\necho "$*" >> "$PODMAN_LOG"\ncase "$1 $2" in *" exists") exit 1 ;; esac\n' > "$STUB/podman"
  printf '#!/bin/sh\ncase "$*" in *http_code*) printf 200 ;; *) echo "Hostname: x" ;; esac\n' > "$STUB/curl"
  chmod +x "$STUB"/*
  # Sourced for slugify, executed for the rest: the real script fits both.
  cp "$BATS_TEST_DIRNAME/../bin/spillway-env.sh" "$STUB/spillway-env"; chmod +x "$STUB/spillway-env"
  cp "$BATS_TEST_DIRNAME/../bin/spillway-settings.sh" "$STUB/spillway-settings"
  run bash "$BATS_TEST_DIRNAME/../verify/verify-workspaces.sh"
  # The database checks need a real PostgreSQL; everything about the CLI passes.
  local l
  for l in "up check/ws-a" "up check/ws-b" "worktree of A" "A answers" "ls --json lists both" \
           "re-running up on A" "down A" "nothing left from A" "down B" "nothing left from B" "branches kept"; do
    [[ "$output" == *"PASS  $l"* ]]
  done
  grep -q -- '--name ws-check-ws-a-web' "$PODMAN_LOG"
  run ! grep -q 'env-check' "$PODMAN_LOG"
  # Every container it starts has the options that `workspace up` checks.
  run ! grep -vE -- '--cpus [0-9.]+ .*--pids-limit' <(grep '^run ' "$PODMAN_LOG")
  run ! grep -v -- '--cap-drop=ALL .*--security-opt=no-new-privileges' <(grep '^run ' "$PODMAN_LOG")
}

# --- verify-access: run queue ----------------------------------------------

# Stub ssh for both hops: client -> environment runs the command here, environment -> runner
# (alias runq-runner) hands the request to the real runq-gate, as sshd would with `restrict`.
# RUNNER_MODE: ok, open (key without restriction), down (does not answer).
runq_setup() {
  export SPILLWAY_RUNQ_HOME="$BATS_TEST_TMPDIR/runq" RUNNER_MODE=ok GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
  export RUNQ_SERVER="$BATS_TEST_DIRNAME/../runq/server"
  unset SPILLWAY_RUNQ_HOST SPILLWAY_RUNQ_SSH SPILLWAY_RUNQ_CONFIG XDG_CONFIG_HOME SPILLWAY_RUNQ_PROJECT
  "$RUNQ_SERVER/runq" init toy 2>/dev/null
  mkdir -p "$HOME/.ssh/config.d" "$HOME/.config/runq" "$HOME/.local/bin"
  touch "$HOME/.ssh/config.d/runq.conf"
  echo SPILLWAY_RUNQ_HOST=runq-runner > "$HOME/.config/runq/config"
  cp "$BATS_TEST_DIRNAME/../runq/client/runq-remote" "$HOME/.local/bin/"
  cp "$BATS_TEST_DIRNAME/../bin/spillway-settings.sh" "$HOME/.local/bin/spillway-settings"
  cat > "$STUB/ssh" <<'STUBEOF'
#!/bin/bash
tty=0 fwd=0 args=("$@")
while [ $# -gt 0 ]; do
  case "$1" in
    -tt) tty=1; shift ;;
    -W) fwd=1; shift 2 ;;
    -o|-F|-i|-R) shift 2 ;;
    -*) shift ;;
    *) break ;;
  esac
done
dest=$1; shift
if [ "$dest" != runq-runner ]; then
  case "$*" in *runq_probe*) exec bash -c "$*" ;; *) exit 1 ;; esac
fi
[ "$RUNNER_MODE" != down ] || { echo "ssh: connect: Connection refused" >&2; exit 255; }
if [ "$RUNNER_MODE" = open ]; then
  [ $fwd = 0 ] || { echo SSH-2.0-x; exit 0; }
  case "$*" in
    git-receive-pack*) repo=${*#*\'}; exec git-receive-pack "$SPILLWAY_RUNQ_HOME/repos/${repo%\'}" ;;
    git-upload-pack*) repo=${*#*\'}; exec git-upload-pack "$SPILLWAY_RUNQ_HOME/repos/${repo%\'}" ;;
    "runq status") exec "$RUNQ_SERVER/runq" status ;;
    *) exit 0 ;;
  esac
fi
[ $fwd = 0 ] || { echo "channel 0: open failed: administratively prohibited: open failed" >&2; exit 255; }
[ $tty = 0 ] || echo "PTY allocation request failed on channel 0" >&2
SSH_ORIGINAL_COMMAND="$*" SSH_CLIENT="127.0.0.1 0 22" exec "$RUNQ_SERVER/runq-gate"
STUBEOF
  chmod +x "$STUB/ssh"
  A="$BATS_TEST_DIRNAME/../verify/verify-access.sh"
}
queue_section() { sed -n '/^== Run queue/,/^$/p' <<< "$output"; }

@test "verify-access: the seven run queue checks pass on a restricted key" {
  runq_setup
  SPILLWAY_RUNQ_PROJECT=toy run bash "$A"
  [ "$(queue_section | grep -c '^PASS')" -eq 7 ]
  [ "$(queue_section | grep -cE '^(FAIL|SKIP)')" -eq 0 ]
}

@test "verify-access: no runner configured, one skip line and no failure" {
  runq_setup
  rm "$HOME/.ssh/config.d/runq.conf"
  SPILLWAY_RUNQ_PROJECT=toy run bash "$A"
  [[ "$(queue_section)" == *"SKIP  7 run queue checks: no runner configured"* ]]
  [ "$(queue_section | grep -cE '^(PASS|FAIL)')" -eq 0 ]
}

@test "verify-access: without SPILLWAY_RUNQ_PROJECT only the push check is skipped" {
  runq_setup
  run bash "$A"
  [ "$(queue_section | grep -c '^PASS')" -eq 6 ]
  [[ "$(queue_section)" == *"SKIP  push to refs/heads/* refused: set SPILLWAY_RUNQ_PROJECT"* ]]
}

@test "verify-access: a runner that does not answer is not taken for a refusal" {
  runq_setup
  RUNNER_MODE=down SPILLWAY_RUNQ_PROJECT=toy run bash "$A"
  [ "$(queue_section | grep -c '^FAIL')" -eq 7 ]
}

@test "verify-access: an unrestricted key fails the six refusals and leaves no branch" {
  runq_setup
  git -C "$SPILLWAY_RUNQ_HOME/repos/toy.git" config --unset core.hooksPath
  rm "$SPILLWAY_RUNQ_HOME/repos/toy.git/hooks/pre-receive"
  RUNNER_MODE=open SPILLWAY_RUNQ_PROJECT=toy run bash "$A"
  [ "$(queue_section | grep -c '^FAIL')" -eq 6 ]
  [ -z "$(git -C "$SPILLWAY_RUNQ_HOME/repos/toy.git" for-each-ref)" ]
}

# --- verify-access: operator account ----------------------------------------

@test "verify-access: without the account every operator check fails, none passes by default" {
  access_setup
  printf '#!/bin/sh\nfor cmd; do :; done\ncase "$cmd" in *operator_probe*) exec bash -c "$cmd" ;; *) exit 1 ;; esac\n' > "$STUB/ssh"
  SPILLWAY_OPERATOR_USER=no-such-account run bash "$A"
  local section; section=$(sed -n '/^== Operator account, seen/,/^== Forwarding/p' <<< "$output")
  [ "$(grep -c '^FAIL' <<< "$section")" -eq 6 ]   # all but the refused login
  [[ "$output" == *"SKIP  operator login"* ]]
}
