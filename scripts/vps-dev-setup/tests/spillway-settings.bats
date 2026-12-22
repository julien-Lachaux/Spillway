#!/usr/bin/env bats
# Tests for bin/spillway-settings.sh: settings named SPILLWAY_<NAME>, and the former names while a
# machine is not migrated. Then one real tool per way of reading them.

bats_require_minimum_version 1.5.0

setup() {
  unset DEV_DOMAIN SPILLWAY_DEV_DOMAIN ROOT SPILLWAY_ROOT
  LIB="$BATS_TEST_DIRNAME/../bin/spillway-settings.sh"
  F="$BATS_TEST_TMPDIR/environment.conf"
  source "$LIB"
}

adopted() { adopt_former SPILLWAY_DEV_DOMAIN; printf '%s\n' "${SPILLWAY_DEV_DOMAIN-unset}"; }

@test "environment: former name only, its value is used with one warning naming both" {
  DEV_DOMAIN=old run --separate-stderr adopted
  [ "$output" = old ]
  [ "$stderr" = "[spillway] WARNING: DEV_DOMAIN is deprecated, rename it to SPILLWAY_DEV_DOMAIN" ]
}

@test "environment: new name only, or both (even empty): the new one, no warning" {
  SPILLWAY_DEV_DOMAIN=new run --separate-stderr adopted
  [ "$output" = new ]; [ -z "$stderr" ]
  DEV_DOMAIN=old SPILLWAY_DEV_DOMAIN=new run --separate-stderr adopted
  [ "$output" = new ]; [ -z "$stderr" ]
  DEV_DOMAIN=old SPILLWAY_DEV_DOMAIN='' run --separate-stderr adopted
  [ "$output" = "" ]; [ -z "$stderr" ]
}

@test "environment: neither, nothing is set and nothing is printed" {
  run --separate-stderr adopted
  [ "$output" = unset ]; [ -z "$stderr" ]
}

@test "environment: a script started afterwards does not warn again" {
  export DEV_DOMAIN=old
  adopt_former SPILLWAY_DEV_DOMAIN 2>/dev/null
  run bash -c 'source "$1"; adopt_former SPILLWAY_DEV_DOMAIN; echo "$SPILLWAY_DEV_DOMAIN"' _ "$LIB"
  [ "$output" = old ]
}

@test "file: former only, new only, both, neither" {
  run --separate-stderr conf_get "$F" SPILLWAY_DEV_DOMAIN;  [ -z "$output$stderr" ]   # no file
  echo DEV_DOMAIN=old > "$F"
  [ "$(conf_get "$F" SPILLWAY_DEV_DOMAIN)" = old ]; [ "$(conf_raw "$F" SPILLWAY_DEV_DOMAIN)" = old ]
  run --separate-stderr conf_warn "$F" SPILLWAY_DEV_DOMAIN SPILLWAY_ENV_NAME
  [ -z "$output" ]
  [ "$stderr" = "[spillway] WARNING: DEV_DOMAIN is deprecated, rename it to SPILLWAY_DEV_DOMAIN in $F" ]
  local content
  for content in SPILLWAY_DEV_DOMAIN=new $'DEV_DOMAIN=old\nSPILLWAY_DEV_DOMAIN=new' $'SPILLWAY_DEV_DOMAIN=new\nDEV_DOMAIN=old'; do
    printf '%s\n' "$content" > "$F"
    [ "$(conf_get "$F" SPILLWAY_DEV_DOMAIN)" = new ]
    run --separate-stderr conf_warn "$F" SPILLWAY_DEV_DOMAIN; [ -z "$output$stderr" ]
  done
  echo '# DEV_DOMAIN=no' > "$F"
  [ -z "$(conf_get "$F" SPILLWAY_DEV_DOMAIN)" ]
}

@test "a key that always had the prefix has no former name" {
  echo ROOT=/nope > "$F"
  [ -z "$(conf_get "$F" SPILLWAY_ROOT)" ]
  export ROOT=/nope; adopt_former SPILLWAY_ROOT; [ ! -v SPILLWAY_ROOT ]
}

@test "run instead of sourced: refused" {
  run bash "$LIB"
  [ "$status" -eq 2 ]; [[ "$output" == *"library"* ]]
}

@test "no former name is left in the tools, apart from the documented exceptions" {
  local names='DEV_DOMAIN|ENV_NAME|MAX_WORKSPACES|MAX_WORKSPACES_CEILING|MAX_RUNS|MAX_RUNS_CEILING|AUTO_UPDATE|WORKSPACE_CONTAINER_[A-Z]+|RUNQ_(HOST|SSH|BASE|BASE_REF|CONFIG|POLL|RUNNER_[A-Z]+)|LIMITS_FILE|STATE_DIR'
  cd "$BATS_TEST_DIRNAME/.."
  # A table label, and the check that accepts a machine not migrated yet.
  run grep -nE "(^|[^A-Za-z0-9_])($names)([^A-Za-z0-9_]|\$)" agent/*.sh bin/*.sh runq/*/* verify/*.sh vps/*.sh
  [ "$(grep -vcE '^bin/spillway-env.sh:[0-9]+: +MAX_WORKSPACES "|SPILLWAY_\)\?|unset \{' <<< "$output")" -eq 0 ]
}

# --- real tools ------------------------------------------------------------

@test "spillway-env info: former names in the file still work, one warning per key" {
  export HOME="$BATS_TEST_TMPDIR" SPILLWAY_ALLOW_ROOT=1 SPILLWAY_LIMITS_FILE="$F" SPILLWAY_LAYOUT_VERSION_FILE="$BATS_TEST_TMPDIR/lv"
  export SPILLWAY_MIGRATE_LOCK_FILE="$BATS_TEST_TMPDIR/lock"; echo 4 > "$BATS_TEST_TMPDIR/lv"
  printf 'ENV_NAME=dev-server-1\nDEV_DOMAIN=dev.example.com\nMAX_WORKSPACES=7\n' > "$F"
  run --separate-stderr bash "$BATS_TEST_DIRNAME/../bin/spillway-env.sh" info --json
  [ "$status" -eq 0 ]
  [[ "$output" == '{"name":"dev-server-1","domain":"dev.example.com","limits":{"max_workspaces":7}'* ]]
  [ "${#stderr_lines[@]}" -eq 3 ]
}
