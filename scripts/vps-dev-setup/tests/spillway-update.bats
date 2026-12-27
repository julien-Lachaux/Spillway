#!/usr/bin/env bats
# Tests for bin/spillway-update.sh on throwaway prefixes: hash checked before any
# extraction, install of bin/ (no .sh), migrations/ (replaced as a whole) and
# skills/ as the agent, tools-version record, initial layout version (1 vs latest),
# idempotence. runuser is stubbed: the stub refuses to run `cp` when the agent could
# not read its source (a folder on the way without the "other" bits), since it runs
# under the test user and would otherwise hide that the real agent is denied.

bats_require_minimum_version 1.5.0

setup() {
  export SPILLWAY_TEST_MODE=1 SPILLWAY_ALLOW_NON_ROOT=1
  export SPILLWAY_ETC="$BATS_TEST_TMPDIR/etc" SPILLWAY_BIN_INSTALL_DIR="$BATS_TEST_TMPDIR/bin"
  export SPILLWAY_LIB_INSTALL_DIR="$BATS_TEST_TMPDIR/lib/spillway"
  export SPILLWAY_MIGRATIONS_DIR="$SPILLWAY_LIB_INSTALL_DIR/migrations" SPILLWAY_MIGRATE_LOG="$BATS_TEST_TMPDIR/migrations.log"
  export SPILLWAY_LOCK_DIR="$BATS_TEST_TMPDIR/run-spillway"
  export SPILLWAY_AGENT_USER=agent SPILLWAY_AGENT_HOME="$BATS_TEST_TMPDIR/agent-home" RUNUSER_LOG="$BATS_TEST_TMPDIR/runuser.log"
  mkdir -p "$SPILLWAY_ETC" "$SPILLWAY_AGENT_HOME" "$BATS_TEST_TMPDIR/stub"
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
  set -- env -i HOME="$SPILLWAY_AGENT_HOME" PATH="$PATH" "$@"
  [ "$5" = cp ] && check_cp=1
fi
if [ "${check_cp:-}" = 1 ]; then
  for a in "$@"; do
    case "$a" in env|cp|-*|*=*|"$SPILLWAY_AGENT_HOME"*) continue ;; esac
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
  mkdir -p "$src/scripts/vps-dev-setup/bin" "$src/scripts/vps-dev-setup/migrations" "$src/scripts/vps-dev-setup/skills/spillway-workspace"
  cp "$BATS_TEST_DIRNAME/../bin/spillway-env.sh" "$BATS_TEST_DIRNAME/../bin/spillway-migrate.sh" \
    "$BATS_TEST_DIRNAME/../bin/spillway-settings.sh" "$src/scripts/vps-dev-setup/bin/"
  cp "$BATS_TEST_DIRNAME/../migrations/0001-baseline.sh" "$src/scripts/vps-dev-setup/migrations/"
  printf '#!/usr/bin/env bash\n# run-as: root\nset -euo pipefail\ncase "${1:-}" in plan|check|apply) : ;; *) exit 2 ;; esac\n' \
    > "$src/scripts/vps-dev-setup/migrations/0002-fake.sh"
  echo "# fake skill" > "$src/scripts/vps-dev-setup/skills/spillway-workspace/SKILL.md"
  mkdir -p "$src/scripts/vps-dev-setup/agent" "$src/scripts/vps-dev-setup/verify"
  cp "$BATS_TEST_DIRNAME"/../agent/*.sh "$src/scripts/vps-dev-setup/agent/"
  cp "$BATS_TEST_DIRNAME"/../verify/*.sh "$src/scripts/vps-dev-setup/verify/"
  mkdir -p "$src/scripts/vps-dev-setup/runq/client" "$src/scripts/vps-dev-setup/runq/server"
  cp "$BATS_TEST_DIRNAME"/../runq/server/* "$src/scripts/vps-dev-setup/runq/server/"
  cp "$BATS_TEST_DIRNAME/../runq/client/runq-remote" "$src/scripts/vps-dev-setup/runq/client/"
  ARCHIVE="$BATS_TEST_TMPDIR/tools.tar"
  tar -cf "$ARCHIVE" -C "$src" scripts
  HASH=$(sha256sum "$ARCHIVE" | cut -d' ' -f1)
}

@test "wrong hash is refused before anything is installed" {
  run bash "$SU" "$ARCHIVE" --sha256 "$(printf '0%.0s' $(seq 64))"
  [ "$status" -ne 0 ]
  [[ "$output" == *"sha256 mismatch"* ]]
  [ ! -e "$SPILLWAY_BIN_INSTALL_DIR/spillway-env" ]
  [ ! -e "$SPILLWAY_ETC/tools-version" ]
}

@test "an archive with an unsafe path is refused, even at the head of a long list" {
  mkdir "$BATS_TEST_TMPDIR/many"
  (cd "$BATS_TEST_TMPDIR/many" && seq -f 'a-file-with-a-rather-long-name-%06g' 5000 | xargs touch)
  touch "$BATS_TEST_TMPDIR/outside"
  tar -cf "$ARCHIVE" -P -C "$BATS_TEST_TMPDIR/many" ../outside . -C "$BATS_TEST_TMPDIR/archive-src" scripts
  run bash "$SU" "$ARCHIVE" --sha256 "$(sha256sum "$ARCHIVE" | cut -d' ' -f1)"
  echo "$output" | tail -n 5
  [ "$status" -ne 0 ]
  [[ "$output" == *"unsafe paths"* ]]
  [ ! -e "$SPILLWAY_BIN_INSTALL_DIR/spillway-env" ]
}

@test "installs bin without .sh, replaces migrations, installs skills as the agent, records the hash, ends with migrate status" {
  mkdir -p "$SPILLWAY_LIB_INSTALL_DIR/migrations"; touch "$SPILLWAY_LIB_INSTALL_DIR/migrations/9999-stale.sh"
  run bash "$SU" "$ARCHIVE" --sha256 "$HASH"
  [ "$status" -eq 0 ]
  [ -x "$SPILLWAY_BIN_INSTALL_DIR/spillway-env" ]
  [ -x "$SPILLWAY_BIN_INSTALL_DIR/spillway-migrate" ]
  [ ! -e "$SPILLWAY_BIN_INSTALL_DIR/spillway-env.sh" ]
  # The installed tools find the settings helper next to them.
  echo SPILLWAY_ENV_NAME=dev-server-1 > "$BATS_TEST_TMPDIR/limits"
  [ "$(SPILLWAY_LIMITS_FILE="$BATS_TEST_TMPDIR/limits" SPILLWAY_ALLOW_ROOT=1 "$SPILLWAY_BIN_INSTALL_DIR/spillway-env" name 2>/dev/null)" = dev-server-1 ]
  [ -e "$SPILLWAY_LIB_INSTALL_DIR/migrations/0001-baseline.sh" ]
  [ -e "$SPILLWAY_LIB_INSTALL_DIR/migrations/0002-fake.sh" ]
  [ ! -e "$SPILLWAY_LIB_INSTALL_DIR/migrations/9999-stale.sh" ]
  grep -qx "SHA256=$HASH" "$SPILLWAY_ETC/tools-version"
  [ -e "$SPILLWAY_AGENT_HOME/.claude/skills/spillway-workspace/SKILL.md" ]
  grep -q 'runuser -u agent' "$RUNUSER_LOG"
  [[ "$output" == *"layout version"* ]]   # ends with spillway-migrate status
}

@test "fresh machine (no ~/repos) starts at the latest layout version" {
  run bash "$SU" "$ARCHIVE" --sha256 "$HASH"
  [ "$status" -eq 0 ]
  [ "$(cat "$SPILLWAY_ETC/layout-version")" = "2" ]
}

@test "machine that already has agent projects starts at layout version 1" {
  mkdir -p "$SPILLWAY_AGENT_HOME/repos"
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

@test "root only: SPILLWAY_ALLOW_NON_ROOT is needed to run as non-root under the test switch" {
  run env -u SPILLWAY_ALLOW_NON_ROOT bash "$SU" "$ARCHIVE" --sha256 "$HASH"
  [ "$status" -ne 0 ]
  [[ "$output" == *"root only"* ]]
}

@test "root only: SPILLWAY_ALLOW_NON_ROOT is ignored without the test switch" {
  run env -u SPILLWAY_TEST_MODE bash "$SU" "$ARCHIVE" --sha256 "$HASH"
  [ "$status" -ne 0 ]
  [[ "$output" == *"root only"* ]]
  [ ! -e "$SPILLWAY_BIN_INSTALL_DIR/spillway-env" ]
}

@test "without the test switch, path overrides from the environment are ignored" {
  run env -u SPILLWAY_TEST_MODE SPILLWAY_FORCE_PATH=/evil SPILLWAY_AGENT_USER=evil SPILLWAY_AGENT_HOME=/tmp/evil \
    bash -c 'source "$1"; printf "%s\n" "$PATH" "$SPILLWAY_ETC" "$BIN_INSTALL_DIR" "$LIB_INSTALL_DIR" "$AGENT_USER" "$AGENT_HOME"' _ "$SU"
  [ "$status" -eq 0 ]
  [ "${lines[0]}" = /usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin ]
  [ "${lines[1]}" = /etc/spillway ]
  [ "${lines[2]}" = /usr/local/bin ]
  [ "${lines[3]}" = /usr/local/lib/spillway ]
  [ "${lines[4]}" = spillway-agent ]
  [ "${lines[5]}" != /tmp/evil ]
}

@test "an empty layout-version is reset like a missing one" {
  : > "$SPILLWAY_ETC/layout-version"
  run bash "$SU" "$ARCHIVE" --sha256 "$HASH"
  [ "$status" -eq 0 ]
  [ "$(cat "$SPILLWAY_ETC/layout-version")" = "2" ]
  [[ "$output" == *"initialised layout-version to 2"* ]]
}

@test "a layout-version that is not a number is reset (1 when agent projects exist)" {
  printf 'garbage\n' > "$SPILLWAY_ETC/layout-version"
  mkdir -p "$SPILLWAY_AGENT_HOME/repos"
  run bash "$SU" "$ARCHIVE" --sha256 "$HASH"
  [ "$status" -eq 0 ]
  [ "$(cat "$SPILLWAY_ETC/layout-version")" = "1" ]
}

@test "a valid layout-version is kept" {
  printf '1\n' > "$SPILLWAY_ETC/layout-version"
  run bash "$SU" "$ARCHIVE" --sha256 "$HASH"
  [ "$status" -eq 0 ]
  [ "$(cat "$SPILLWAY_ETC/layout-version")" = "1" ]
  [[ "$output" != *"initialised layout-version"* ]]
}

@test "tools-version and layout-version are written atomically (new files, 644, no temp left)" {
  printf 'SHA256=old\n' > "$SPILLWAY_ETC/tools-version"; : > "$SPILLWAY_ETC/layout-version"
  local tv lv
  tv=$(stat -c %i "$SPILLWAY_ETC/tools-version"); lv=$(stat -c %i "$SPILLWAY_ETC/layout-version")
  run bash "$SU" "$ARCHIVE" --sha256 "$HASH"
  [ "$status" -eq 0 ]
  grep -qx "SHA256=$HASH" "$SPILLWAY_ETC/tools-version"
  [ "$(stat -c %i "$SPILLWAY_ETC/tools-version")" != "$tv" ]
  [ "$(stat -c %i "$SPILLWAY_ETC/layout-version")" != "$lv" ]
  [ "$(stat -c %a "$SPILLWAY_ETC/tools-version")" = 644 ]
  [ "$(stat -c %a "$SPILLWAY_ETC/layout-version")" = 644 ]
  run ls -A "$SPILLWAY_ETC"
  [[ "$output" != *".tmp"* ]]
}

@test "skills are copied from a folder the agent can read (not root's 700 work dir)" {
  run bash "$SU" "$ARCHIVE" --sha256 "$HASH"
  [ "$status" -eq 0 ]
  [[ "$output" != *"agent cannot read"* ]]
  [ -e "$SPILLWAY_AGENT_HOME/.claude/skills/spillway-workspace/SKILL.md" ]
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
  run ! grep -q EVIL "$SPILLWAY_BIN_INSTALL_DIR/spillway-env"
  [ -e "$SPILLWAY_LIB_INSTALL_DIR/migrations/0002-fake.sh" ]
}

@test "unknown agent user fails explicitly" {
  run env -u SPILLWAY_AGENT_HOME SPILLWAY_AGENT_USER=no-such-user-spillway bash "$SU" "$ARCHIVE" --sha256 "$HASH"
  [ "$status" -ne 0 ]
  [[ "$output" == *"cannot find the home of the agent user"* ]]
  [ ! -e "$SPILLWAY_BIN_INSTALL_DIR/spillway-env" ]
}

@test "installs the agent setup scripts and the on-machine check, stale files removed" {
  mkdir -p "$SPILLWAY_LIB_INSTALL_DIR/setup"; touch "$SPILLWAY_LIB_INSTALL_DIR/setup/stale.sh"
  run bash "$SU" "$ARCHIVE" --sha256 "$HASH"
  [ "$status" -eq 0 ]
  [ -x "$SPILLWAY_LIB_INSTALL_DIR/setup/traefik-setup.sh" ]
  [ -x "$SPILLWAY_LIB_INSTALL_DIR/setup/git-identity-setup.sh" ]
  [ ! -e "$SPILLWAY_LIB_INSTALL_DIR/setup/stale.sh" ]
  [ "$(ls "$SPILLWAY_LIB_INSTALL_DIR/verify")" = verify-workspaces.sh ]
}

@test "same archive recorded by an older spillway-update (no setup/): installed again" {
  bash "$SU" "$ARCHIVE" --sha256 "$HASH" >/dev/null 2>&1
  rm -r "$SPILLWAY_LIB_INSTALL_DIR/setup"
  run bash "$SU" "$ARCHIVE" --sha256 "$HASH"
  [ "$status" -eq 0 ]
  [ -x "$SPILLWAY_LIB_INSTALL_DIR/setup/traefik-setup.sh" ]
}

@test "installs runq-remote where runq-client-setup.sh looks for it" {
  bash "$SU" "$ARCHIVE" --sha256 "$HASH" >/dev/null 2>&1
  [ -x "$SPILLWAY_LIB_INSTALL_DIR/setup/../runq/client/runq-remote" ]
  # The programs of a runner, as bootstrap.sh lays them out.
  [ "$(ls -A "$SPILLWAY_LIB_INSTALL_DIR/runq" | tr '\n' ' ')" = "client runq runq-gate spillway-settings " ]
  # Recorded by an older spillway-update, without runq/: installed again.
  rm -r "$SPILLWAY_LIB_INSTALL_DIR/runq"
  run bash "$SU" "$ARCHIVE" --sha256 "$HASH"
  [ "$status" -eq 0 ]
  [ -x "$SPILLWAY_LIB_INSTALL_DIR/runq/client/runq-remote" ]
}
