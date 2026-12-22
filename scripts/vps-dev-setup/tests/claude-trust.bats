#!/usr/bin/env bats
# Tests for claude-trust.sh, against a throwaway HOME (never the real ~/.claude.json).

bats_require_minimum_version 1.5.0

setup() {
  export HOME="$BATS_TEST_TMPDIR/home"; mkdir -p "$HOME"
  unset SPILLWAY_CLAUDE_JSON
  CT="$BATS_TEST_DIRNAME/../bin/claude-trust.sh"
  CJ="$HOME/.claude.json"
  mkdir -p "$BATS_TEST_TMPDIR/a" "$BATS_TEST_TMPDIR/b"
  A=$(cd "$BATS_TEST_TMPDIR/a" && pwd -P); B=$(cd "$BATS_TEST_TMPDIR/b" && pwd -P)
}

# jq-free JSON query: py <file> <python expression on d>
py() { python3 -c "import json,sys; d=json.load(open(sys.argv[1])); print($2)" "$1"; }

file_mode() { stat -c '%a' "$1"; }

@test "check_dirs: relative path is a usage error (2)" {
  # shellcheck source=../bin/claude-trust.sh
  source "$CT"
  run check_dirs relative/dir
  [ "$status" -eq 2 ]
}

@test "check_dirs: missing directory exits 1" {
  # shellcheck source=../bin/claude-trust.sh
  source "$CT"
  run check_dirs "$BATS_TEST_TMPDIR/nope"
  [ "$status" -eq 1 ]
}

@test "no argument: usage, exit 2" {
  run bash "$CT"
  [ "$status" -eq 2 ]
  [[ "$output" == *usage* ]]
}

@test "relative path: exit 2 and config not created" {
  run bash "$CT" "$A" relative
  [ "$status" -eq 2 ]
  [ ! -e "$CJ" ]
}

@test "missing directory: exit 1 and config not created" {
  run bash "$CT" "$BATS_TEST_TMPDIR/missing"
  [ "$status" -eq 1 ]
  [ ! -e "$CJ" ]
}

@test "creates ~/.claude.json from scratch, mode 600" {
  run bash "$CT" "$A"
  [ "$status" -eq 0 ]
  [ "$(py "$CJ" "d['projects']['$A']['hasTrustDialogAccepted']")" = "True" ]
  [ "$(file_mode "$CJ")" = "600" ]
}

@test "stores the realpath, not a symlink" {
  ln -s "$A" "$BATS_TEST_TMPDIR/link"
  bash "$CT" "$BATS_TEST_TMPDIR/link" >/dev/null
  [ "$(py "$CJ" "'$A' in d['projects']")" = "True" ]
  [ "$(py "$CJ" "'$BATS_TEST_TMPDIR/link' in d['projects']")" = "False" ]
}

@test "preserves other keys, projects and per-project fields" {
  cat > "$CJ" <<EOF
{"numStartups": 3, "oauthAccount": {"x": 1},
 "projects": {"/other": {"hasTrustDialogAccepted": false},
              "$A": {"allowedTools": ["Read"], "hasTrustDialogAccepted": false}}}
EOF
  bash "$CT" "$A" "$B" >/dev/null
  [ "$(py "$CJ" "d['numStartups']")" = "3" ]
  [ "$(py "$CJ" "d['oauthAccount']")" = "{'x': 1}" ]
  [ "$(py "$CJ" "d['projects']['/other']['hasTrustDialogAccepted']")" = "False" ]
  [ "$(py "$CJ" "d['projects']['$A']['allowedTools']")" = "['Read']" ]
  [ "$(py "$CJ" "d['projects']['$A']['hasTrustDialogAccepted']")" = "True" ]
  [ "$(py "$CJ" "d['projects']['$B']['hasTrustDialogAccepted']")" = "True" ]
}

@test "idempotent: running twice gives the same file" {
  bash "$CT" "$A" >/dev/null
  cp "$CJ" "$BATS_TEST_TMPDIR/first"
  bash "$CT" "$A" >/dev/null
  cmp "$CJ" "$BATS_TEST_TMPDIR/first"
}

@test "invalid JSON: exit non-zero, file left untouched" {
  printf '{not json' > "$CJ"
  run bash "$CT" "$A"
  [ "$status" -ne 0 ]
  [ "$(cat "$CJ")" = "{not json" ]
}

@test "concurrent calls do not lose entries" {
  local i pids=()
  for i in $(seq 1 20); do mkdir -p "$BATS_TEST_TMPDIR/c/$i"; done
  for i in $(seq 1 20); do
    bash "$CT" "$BATS_TEST_TMPDIR/c/$i" >/dev/null & pids+=($!)
  done
  for p in "${pids[@]}"; do wait "$p"; done
  [ "$(py "$CJ" "sum(1 for k in d['projects'] if '/c/' in k)")" = "20" ]
}
