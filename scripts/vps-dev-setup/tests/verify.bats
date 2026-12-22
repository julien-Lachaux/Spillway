#!/usr/bin/env bats
# Tests for the verify/ scripts that can run with fakes: the settings checks of
# verify-access.sh (stub ssh) and verify-workspaces.sh against the real spillway-env.sh
# (stub podman and curl).

bats_require_minimum_version 1.5.0

setup() {
  STUB="$BATS_TEST_TMPDIR/stub"; mkdir -p "$STUB"
  export HOME="$BATS_TEST_TMPDIR/home"; mkdir -p "$HOME"
  export PATH="$STUB:$PATH"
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
  printf 'ENV_NAME=dev-server-1\nMAX_WORKSPACES=4\n' > "$FAKE_ETC/environment.conf"
  chmod 444 "$FAKE_ETC/environment.conf"; chmod 555 "$FAKE_ETC"
  run bash "$A"
  chmod 755 "$FAKE_ETC"
  [ "$(grep -cE '^PASS  (/etc/spillway|environment.conf)' <<< "$output")" -eq 4 ]
}

@test "verify-access: writable or incomplete settings fail" {
  [ "$EUID" -ne 0 ] || skip "root writes everywhere"
  access_setup
  printf 'MAX_WORKSPACES=many\n' > "$FAKE_ETC/environment.conf"
  run bash "$A"
  [ "$status" -ne 0 ]
  [ "$(grep -cE '^FAIL  (/etc/spillway|environment.conf)' <<< "$output")" -eq 4 ]
}

@test "verify-workspaces: drives spillway-env workspace with the new hook and names" {
  export LIMITS_FILE="$BATS_TEST_TMPDIR/limits" LAYOUT_VERSION_FILE="$BATS_TEST_TMPDIR/lv"
  export MIGRATE_LOCK_FILE="$BATS_TEST_TMPDIR/lock" PODMAN_LOG="$BATS_TEST_TMPDIR/podman.log"
  unset DEV_DOMAIN SPILLWAY_ROOT
  echo DEV_DOMAIN=dev.example.com > "$LIMITS_FILE"; echo 3 > "$LAYOUT_VERSION_FILE"
  printf '#!/bin/sh\necho "$*" >> "$PODMAN_LOG"\ncase "$1 $2" in *" exists") exit 1 ;; esac\n' > "$STUB/podman"
  printf '#!/bin/sh\ncase "$*" in *http_code*) printf 200 ;; *) echo "Hostname: x" ;; esac\n' > "$STUB/curl"
  chmod +x "$STUB"/*
  # Sourced for slugify, executed for the rest: the real script fits both.
  cp "$BATS_TEST_DIRNAME/../bin/spillway-env.sh" "$STUB/spillway-env"; chmod +x "$STUB/spillway-env"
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
