#!/usr/bin/env bats
# Tests for migrations/0001-baseline.sh: plan is empty, check passes, apply is a
# no-op and idempotent.

bats_require_minimum_version 1.5.0

M="$BATS_TEST_DIRNAME/../migrations/0001-baseline.sh"

@test "0001-baseline: has a run-as header and the three subcommands" {
  grep -q '^# run-as: root' "$M"
  run bash "$M" plan;  [ "$status" -eq 0 ]; [ -z "$output" ]
  run bash "$M" check; [ "$status" -eq 0 ]
  run bash "$M" apply; [ "$status" -eq 0 ]
  run bash "$M" bogus; [ "$status" -eq 2 ]
}

@test "0001-baseline: apply is idempotent (no-op twice)" {
  run bash "$M" apply; [ "$status" -eq 0 ]
  run bash "$M" apply; [ "$status" -eq 0 ]
}
