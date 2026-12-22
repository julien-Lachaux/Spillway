#!/usr/bin/env bats
# Consistency of the layout guard: every guarded bin/ script declares the same
# LAYOUT_VERSION, equal to the highest migration number, and every migration
# declares a run-as header. This stops a release where one is bumped and not
# the other.

bats_require_minimum_version 1.5.0

AREA="$BATS_TEST_DIRNAME/.."

@test "every guarded bin/ script declares the same LAYOUT_VERSION, equal to the highest migration" {
  local expected v script
  expected=$(ls "$AREA"/migrations/ | sed -n 's/^\([0-9]\{4\}\)-.*\.sh$/\1/p' | sort -n | tail -n1)
  [ -n "$expected" ]
  for script in repo-add spillway-env spillway-group; do
    v=$(sed -n 's/^LAYOUT_VERSION=\([0-9][0-9]*\)$/\1/p' "$AREA/bin/$script.sh")
    [ -n "$v" ]
    [ "$((10#$v))" -eq "$((10#$expected))" ]
  done
}

@test "spillway-git-identity touches no layout: no guard" {
  ! grep -q '^LAYOUT_VERSION=' "$AREA/bin/spillway-git-identity.sh"
}

@test "every migration declares a run-as header" {
  local m
  for m in "$AREA"/migrations/*.sh; do
    grep -qE '^# run-as: (root|agent)' "$m" || { echo "missing run-as header in $m" >&2; exit 1; }
  done
}

@test "migration 0002 declares its dependencies, python3 and git included" {
  local req
  req=$(sed -n 's/^# requires:[[:space:]]*//p' "$AREA/migrations/0002-project-folders.sh")
  [[ " $req " == *" python3 "* && " $req " == *" git "* ]]
}

@test "the guarded tools default to the root-owned migration lock" {
  local script
  for script in repo-add spillway-env spillway-group; do
    grep -q '^SPILLWAY_MIGRATE_LOCK_FILE="${SPILLWAY_MIGRATE_LOCK_FILE:-/run/spillway/spillway-migrate.lock}"$' "$AREA/bin/$script.sh"
  done
}
