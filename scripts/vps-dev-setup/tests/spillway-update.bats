#!/usr/bin/env bats
# Tests for bin/spillway-update.sh on throwaway prefixes: hash checked before any
# extraction, install of bin/ (no .sh), migrations/ (replaced as a whole) and
# skills/ as the agent, tools-version record, initial layout version (1 vs latest),
# idempotence. runuser is stubbed: the stub refuses to run `cp` when the agent could
# not read its source (a folder on the way without the "other" bits), since it runs
# under the test user and would otherwise hide that the real agent is denied.

bats_require_minimum_version 1.5.0

setup() {
  export SPILLWAY_ALLOW_ROOT=1
  export SPILLWAY_ETC="$BATS_TEST_TMPDIR/etc" BIN_INSTALL_DIR="$BATS_TEST_TMPDIR/bin"
  export LIB_INSTALL_DIR="$BATS_TEST_TMPDIR/lib/spillway"
  export MIGRATIONS_DIR="$LIB_INSTALL_DIR/migrations" MIGRATE_LOG="$BATS_TEST_TMPDIR/migrations.log"
  export LOCK_FILE="$BATS_TEST_TMPDIR/migrate.lock"
  export AGENT_USER=agent AGENT_HOME="$BATS_TEST_TMPDIR/agent-home" RUNUSER_LOG="$BATS_TEST_TMPDIR/runuser.log"
  mkdir -p "$SPILLWAY_ETC" "$AGENT_HOME" "$BATS_TEST_TMPDIR/stub"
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
if [ "$1" = env ]; then
  shift
  while [ $# -gt 0 ]; do case "$1" in -i|*=*) shift ;; *) break ;; esac; done
  set -- env -i HOME="$AGENT_HOME" PATH="$PATH" "$@"
  [ "$5" = cp ] && check_cp=1
fi
if [ "${check_cp:-}" = 1 ]; then
  for a in "$@"; do
    case "$a" in env|cp|-*|*=*|"$AGENT_HOME"*) continue ;; esac
    p=$a
    [ -f "$p" ] && { [ "$(( 0$(stat -c %a "$p") & 4 ))" -ne 0 ] || { echo "agent cannot read $p" >&2; exit 1; }; }
    while [ "$p" != / ] && [ "$p" != /tmp ]; do
      [ -d "$p" ] && { [ "$(( 0$(stat -c %a "$p") & 5 ))" -eq 5 ] || { echo "agent cannot read $p" >&2; exit 1; }; }
      p=$(dirname "$p")
    done
  done
fi
exec "$@"
EOF
  chmod +x "$BATS_TEST_TMPDIR/stub/runuser"
  export SPILLWAY_FORCE_PATH="$BATS_TEST_TMPDIR/stub:$PATH"
  SU="$BATS_TEST_DIRNAME/../bin/spillway-update.sh"
  # A fake tooling archive, shaped like `git archive <ref> scripts/vps-dev-setup`.
  local src="$BATS_TEST_TMPDIR/archive-src"
  mkdir -p "$src/scripts/vps-dev-setup/bin" "$src/scripts/vps-dev-setup/migrations" "$src/scripts/vps-dev-setup/skills/spillway-env"
  cp "$BATS_TEST_DIRNAME/../bin/spillway-env.sh" "$BATS_TEST_DIRNAME/../bin/spillway-migrate.sh" "$src/scripts/vps-dev-setup/bin/"
  cp "$BATS_TEST_DIRNAME/../migrations/0001-baseline.sh" "$src/scripts/vps-dev-setup/migrations/"
  printf '#!/usr/bin/env bash\n# run-as: root\nset -euo pipefail\ncase "${1:-}" in plan|check|apply) : ;; *) exit 2 ;; esac\n' \
    > "$src/scripts/vps-dev-setup/migrations/0002-fake.sh"
  echo "# fake skill" > "$src/scripts/vps-dev-setup/skills/spillway-env/SKILL.md"
  ARCHIVE="$BATS_TEST_TMPDIR/tools.tar"
  tar -cf "$ARCHIVE" -C "$src" scripts
  HASH=$(sha256sum "$ARCHIVE" | cut -d' ' -f1)
}

@test "wrong hash is refused before anything is installed" {
  run bash "$SU" "$ARCHIVE" --sha256 "$(printf '0%.0s' $(seq 64))"
  [ "$status" -ne 0 ]
  [[ "$output" == *"sha256 mismatch"* ]]
  [ ! -e "$BIN_INSTALL_DIR/spillway-env" ]
  [ ! -e "$SPILLWAY_ETC/tools-version" ]
}

@test "installs bin without .sh, replaces migrations, installs skills as the agent, records the hash, ends with migrate status" {
  mkdir -p "$LIB_INSTALL_DIR/migrations"; touch "$LIB_INSTALL_DIR/migrations/9999-stale.sh"
  run bash "$SU" "$ARCHIVE" --sha256 "$HASH"
  [ "$status" -eq 0 ]
  [ -x "$BIN_INSTALL_DIR/spillway-env" ]
  [ -x "$BIN_INSTALL_DIR/spillway-migrate" ]
  [ ! -e "$BIN_INSTALL_DIR/spillway-env.sh" ]
  [ -e "$LIB_INSTALL_DIR/migrations/0001-baseline.sh" ]
  [ -e "$LIB_INSTALL_DIR/migrations/0002-fake.sh" ]
  [ ! -e "$LIB_INSTALL_DIR/migrations/9999-stale.sh" ]
  grep -qx "SHA256=$HASH" "$SPILLWAY_ETC/tools-version"
  [ -e "$AGENT_HOME/.claude/skills/spillway-env/SKILL.md" ]
  grep -q 'runuser -u agent' "$RUNUSER_LOG"
  [[ "$output" == *"layout version"* ]]   # ends with spillway-migrate status
}

@test "fresh machine (no ~/repos) starts at the latest layout version" {
  run bash "$SU" "$ARCHIVE" --sha256 "$HASH"
  [ "$status" -eq 0 ]
  [ "$(cat "$SPILLWAY_ETC/layout-version")" = "2" ]
}

@test "machine that already has agent projects starts at layout version 1" {
  mkdir -p "$AGENT_HOME/repos"
  run bash "$SU" "$ARCHIVE" --sha256 "$HASH"
  [ "$status" -eq 0 ]
  [ "$(cat "$SPILLWAY_ETC/layout-version")" = "1" ]
  [[ "$output" == *"Migrations pending (v1 -> v2)"* ]]
}

@test "the same archive twice changes nothing" {
  bash "$SU" "$ARCHIVE" --sha256 "$HASH" >/dev/null 2>&1
  local first; first=$(cat "$SPILLWAY_ETC/tools-version")
  run bash "$SU" "$ARCHIVE" --sha256 "$HASH"
  [ "$status" -eq 0 ]
  [[ "$output" == *"already at this version"* ]]
  [ "$(cat "$SPILLWAY_ETC/tools-version")" = "$first" ]
}

@test "root only (SPILLWAY_ALLOW_ROOT is the CI switch)" {
  run env -u SPILLWAY_ALLOW_ROOT bash "$SU" "$ARCHIVE" --sha256 "$HASH"
  [ "$status" -ne 0 ]
  [[ "$output" == *"root only"* ]]
}

@test "skills are copied from a folder the agent can read (not root's 700 work dir)" {
  run bash "$SU" "$ARCHIVE" --sha256 "$HASH"
  [ "$status" -eq 0 ]
  [[ "$output" != *"agent cannot read"* ]]
  [ -e "$AGENT_HOME/.claude/skills/spillway-env/SKILL.md" ]
  grep -qx "SHA256=$HASH" "$SPILLWAY_ETC/tools-version"
}

@test "an archive swapped right after the hash check is never read (TOCTOU)" {
  # Evil archive: same layout, but a marker in bin/.
  local evil="$BATS_TEST_TMPDIR/evil-src"
  mkdir -p "$evil/scripts/vps-dev-setup/bin" "$evil/scripts/vps-dev-setup/migrations"
  printf '#!/bin/sh\necho EVIL\n' > "$evil/scripts/vps-dev-setup/bin/spillway-env.sh"
  cp "$BATS_TEST_DIRNAME/../migrations/0001-baseline.sh" "$evil/scripts/vps-dev-setup/migrations/"
  tar -cf "$BATS_TEST_TMPDIR/evil.tar" -C "$evil" scripts
  # sha256sum stub: hash as usual, then swap the archive at the path given by the operator.
  local real; real=$(command -v sha256sum)
  printf '#!/bin/sh\n"%s" "$@"\ncp "%s" "%s"\n' "$real" "$BATS_TEST_TMPDIR/evil.tar" "$ARCHIVE" \
    > "$BATS_TEST_TMPDIR/stub/sha256sum"
  chmod +x "$BATS_TEST_TMPDIR/stub/sha256sum"
  run bash "$SU" "$ARCHIVE" --sha256 "$HASH"
  [ "$status" -eq 0 ]
  cmp -s "$ARCHIVE" "$BATS_TEST_TMPDIR/evil.tar"   # the swap did happen
  run ! grep -q EVIL "$BIN_INSTALL_DIR/spillway-env"
  [ -e "$LIB_INSTALL_DIR/migrations/0002-fake.sh" ]
}

@test "unknown agent user fails explicitly" {
  run env -u AGENT_HOME AGENT_USER=no-such-user-spillway bash "$SU" "$ARCHIVE" --sha256 "$HASH"
  [ "$status" -ne 0 ]
  [[ "$output" == *"cannot find the home of the agent user"* ]]
  [ ! -e "$BIN_INSTALL_DIR/spillway-env" ]
}
