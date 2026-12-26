#!/usr/bin/env bats
# Tests for the settings file helpers of vps/bootstrap.sh, sourced as non-root on temporary
# paths. The rest of the script changes a real machine and is covered by verify-access.sh.

bats_require_minimum_version 1.5.0

setup() {
  export SPILLWAY_PUBKEY_FILE=/dev/null SPILLWAY_ENV_NAME=dev-server-1 SPILLWAY_DEV_DOMAIN=dev.example.com SPILLWAY_OPERATOR="Jane Doe"
  export SPILLWAY_TS_HOSTNAME=dev-server-1
  unset SPILLWAY_MAX_WORKSPACES
  B="$BATS_TEST_DIRNAME/../vps/bootstrap.sh"
  CONF="$BATS_TEST_TMPDIR/environment.conf"
  ORIG_PATH=$PATH
}

load_helpers() { source "$B"; PATH=$ORIG_PATH; }

@test "refuses to run without a setting that has no default, and names it" {
  local v
  for v in SPILLWAY_ENV_NAME SPILLWAY_DEV_DOMAIN SPILLWAY_OPERATOR SPILLWAY_TS_HOSTNAME; do
    run env -u "$v" bash -c 'source "$1"' _ "$B"
    [ "$status" -ne 0 ]
    [[ "$output" == *"set $v"* ]]
  done
}

@test "validate_settings: good values pass, bad ones are named" {
  load_helpers
  validate_settings
  SPILLWAY_ENV_NAME=Dev_1 run validate_settings;                 [ "$status" -ne 0 ]; [[ "$output" == *SPILLWAY_ENV_NAME* ]]
  SPILLWAY_DEV_DOMAIN='x y' run validate_settings;               [ "$status" -ne 0 ]; [[ "$output" == *SPILLWAY_DEV_DOMAIN* ]]
  SPILLWAY_OPERATOR=$'a\nSPILLWAY_MAX_WORKSPACES=99' run validate_settings; [ "$status" -ne 0 ]
  local n
  for n in 0 -1 abc 1.5; do
    SPILLWAY_MAX_WORKSPACES=$n run validate_settings;   [ "$status" -ne 0 ]; [[ "$output" == *positive* ]]
  done
}

@test "creates environment.conf with mode 644, every key, readable by the tools" {
  load_helpers
  umask 077
  run create_environment_conf "$CONF"
  [ "$status" -eq 0 ]
  [ "$(stat -c %a "$CONF")" = 644 ]
  [ "$(grep -v '^#' "$CONF")" = "SPILLWAY_ENV_NAME=dev-server-1
SPILLWAY_DEV_DOMAIN=dev.example.com
SPILLWAY_OPERATOR=Jane Doe
SPILLWAY_MAX_WORKSPACES=4
SPILLWAY_WORKSPACE_CONTAINER_CPUS=1
SPILLWAY_WORKSPACE_CONTAINER_MEMORY=512m
SPILLWAY_WORKSPACE_CONTAINER_PIDS=256
SPILLWAY_MAX_WORKSPACES_CEILING=4
SPILLWAY_AUTO_UPDATE=patch
SPILLWAY_MAX_RUNS=1
SPILLWAY_MAX_RUNS_CEILING=4" ]
  [ "$(ls "$BATS_TEST_TMPDIR"/environment.conf* | wc -l)" -eq 1 ]
  [ "$(SPILLWAY_LIMITS_FILE="$CONF" SPILLWAY_LAYOUT_VERSION_FILE=/nonexistent bash "$BATS_TEST_DIRNAME/../bin/spillway-env.sh" name 2>/dev/null)" = dev-server-1 ]
}

@test "the ceiling is never below the chosen limit" {
  export SPILLWAY_MAX_WORKSPACES=9
  load_helpers
  [ "$(environment_conf | grep -c '^SPILLWAY_MAX_WORKSPACES\(_CEILING\)\?=9$')" -eq 2 ]
}

@test "a second run leaves an existing file byte-for-byte unchanged" {
  printf 'SPILLWAY_MAX_WORKSPACES=2\n# mine' > "$CONF"
  local before; before=$(sha256sum "$CONF")
  load_helpers
  run create_environment_conf "$CONF"
  [ "$status" -eq 0 ]; [[ "$output" == *"content kept"* ]]
  [ "$(sha256sum "$CONF")" = "$before" ]
}

@test "the default limit is the same in bootstrap.sh and spillway-env.sh" {
  load_helpers
  local d; d=$(sed -n 's/^DEFAULT_MAX_WORKSPACES=\([0-9]*\).*/\1/p' "$BATS_TEST_DIRNAME/../bin/spillway-env.sh")
  [ "$SPILLWAY_MAX_WORKSPACES" = "$d" ]
}

@test "executed as non-root, it stops at once" {
  [ "$EUID" -ne 0 ] || skip "would configure this machine"
  run bash "$B"
  [ "$status" -ne 0 ]; [[ "$output" == *"run as root"* ]]
}
