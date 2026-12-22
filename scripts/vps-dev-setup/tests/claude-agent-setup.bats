#!/usr/bin/env bats
# End-to-end tests for claude-agent-setup.sh, against a throwaway HOME.

bats_require_minimum_version 1.5.0

setup() {
  export SPILLWAY_ALLOW_ROOT=1
  export HOME="$BATS_TEST_TMPDIR/home"; mkdir -p "$HOME"
  unset SPILLWAY_CLAUDE_SETTINGS SPILLWAY_BIN_DIR
  SETUP="$BATS_TEST_DIRNAME/../agent/claude-agent-setup.sh"
  S="$HOME/.claude/settings.json"
}

py() { python3 -c "import json,sys; d=json.load(open(sys.argv[1])); print($2)" "$1"; }

file_mode() { stat -c '%a' "$1"; }

@test "from scratch: auto mode, allowlist, mode 600, claude-trust installed" {
  run bash "$SETUP"
  [ "$status" -eq 0 ]
  [ "$(py "$S" "d['permissions']['defaultMode']")" = "auto" ]
  [ "$(py "$S" "'Bash(cargo test:*)' in d['permissions']['allow']")" = "True" ]
  [ "$(py "$S" "'Bash(podman logs:*)' in d['permissions']['allow']")" = "True" ]
  [ "$(py "$S" "len(d['permissions']['allow'])")" = "34" ]
  [ "$(file_mode "$S")" = "600" ]
  [ -x "$HOME/.local/bin/claude-trust" ]
  cmp "$HOME/.local/bin/claude-trust" "$BATS_TEST_DIRNAME/../bin/claude-trust.sh"
}

@test "never adds a push rule nor bypassPermissions" {
  bash "$SETUP" >/dev/null
  run grep -qi 'push' "$S"
  [ "$status" -ne 0 ]
  run grep -q 'bypassPermissions' "$S"
  [ "$status" -ne 0 ]
}

@test "merge: keeps existing keys and rules, adds missing ones without duplicates" {
  mkdir -p "$HOME/.claude"
  cat > "$S" <<'EOF'
{"model": "x", "env": {"A": "1"},
 "permissions": {"allow": ["Read(~/notes/**)", "Bash(cargo test:*)"],
                 "deny": ["Bash(rm:*)"], "defaultMode": "default"}}
EOF
  run bash "$SETUP"
  [ "$status" -eq 0 ]
  [ "$(py "$S" "d['model']")" = "x" ]
  [ "$(py "$S" "d['env']")" = "{'A': '1'}" ]
  [ "$(py "$S" "d['permissions']['deny']")" = "['Bash(rm:*)']" ]
  [ "$(py "$S" "d['permissions']['allow'][0]")" = "Read(~/notes/**)" ]
  [ "$(py "$S" "d['permissions']['allow'].count('Bash(cargo test:*)')")" = "1" ]
  [ "$(py "$S" "len(d['permissions']['allow'])")" = "35" ]
  [ "$(py "$S" "d['permissions']['defaultMode']")" = "auto" ]
}

@test "merge: a timestamped backup of the previous file is kept, mode 600" {
  mkdir -p "$HOME/.claude"
  echo '{"model": "x"}' > "$S"
  bash "$SETUP" >/dev/null
  run compgen -G "$S.bak-*"
  [ "$status" -eq 0 ]
  [ "$(echo "$output" | wc -l)" -eq 1 ]
  [ "$(cat "$output")" = '{"model": "x"}' ]
  [ "$(file_mode "$output")" = "600" ]
}

@test "idempotent: second run leaves the same file and makes no new backup" {
  bash "$SETUP" >/dev/null
  cp "$S" "$BATS_TEST_TMPDIR/first"
  run bash "$SETUP"
  [ "$status" -eq 0 ]
  [[ "$output" == *"already up to date"* ]]
  cmp "$S" "$BATS_TEST_TMPDIR/first"
  run compgen -G "$S.bak-*"
  [ "$status" -ne 0 ]
}

@test "--dry-run prints the merged settings and writes nothing" {
  run --separate-stderr bash "$SETUP" --dry-run
  [ "$status" -eq 0 ]
  echo "$output" | python3 -c 'import json,sys; assert json.load(sys.stdin)["permissions"]["defaultMode"] == "auto"'
  [ ! -e "$S" ]
  [ ! -e "$HOME/.local/bin/claude-trust" ]
}

@test "invalid JSON: exit non-zero, file left untouched, no backup" {
  mkdir -p "$HOME/.claude"
  printf '{oops' > "$S"
  run bash "$SETUP"
  [ "$status" -ne 0 ]
  [ "$(cat "$S")" = "{oops" ]
  run compgen -G "$S.bak-*"
  [ "$status" -ne 0 ]
}

@test "unknown option: usage, exit 2" {
  run bash "$SETUP" --force
  [ "$status" -eq 2 ]
}

@test "installed by spillway-update (no ../bin): takes claude-trust from the installed tools" {
  mkdir -p "$BATS_TEST_TMPDIR/lib/setup" "$BATS_TEST_TMPDIR/bin"
  cp "$SETUP" "$BATS_TEST_TMPDIR/lib/setup/"
  export SPILLWAY_CLAUDE_TRUST_INSTALLED="$BATS_TEST_TMPDIR/bin/claude-trust"
  cp "$BATS_TEST_DIRNAME/../bin/spillway-settings.sh" "$BATS_TEST_TMPDIR/lib/setup/"
  run bash "$BATS_TEST_TMPDIR/lib/setup/claude-agent-setup.sh"
  [ "$status" -ne 0 ]; [[ "$output" == *"spillway-update"* ]]; [ ! -e "$S" ]
  cp "$BATS_TEST_DIRNAME/../bin/claude-trust.sh" "$SPILLWAY_CLAUDE_TRUST_INSTALLED"
  run bash "$BATS_TEST_TMPDIR/lib/setup/claude-agent-setup.sh"
  [ "$status" -eq 0 ]
  cmp "$HOME/.local/bin/claude-trust" "$SPILLWAY_CLAUDE_TRUST_INSTALLED"
  # The installed copy works alone: its settings helper is next to it.
  "$HOME/.local/bin/claude-trust" "$BATS_TEST_TMPDIR"
}
