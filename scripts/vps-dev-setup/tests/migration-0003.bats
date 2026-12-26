#!/usr/bin/env bats
# Tests for migrations/0003-workspaces.sh on a throwaway HOME and /etc/spillway with the
# old names: two live workspaces, one whose worktree is gone, stub hooks, routes, exports
# in ~/.bashrc and the old skill. runuser and podman are stubbed: nothing here touches
# root, the real containers or the real home.

bats_require_minimum_version 1.5.0

setup() {
  export AGENT_USER=agent AGENT_HOME="$BATS_TEST_TMPDIR/home" SPILLWAY_ETC="$BATS_TEST_TMPDIR/etc"
  STUB="$BATS_TEST_TMPDIR/stub"; T="$BATS_TEST_TMPDIR"
  STATE="$AGENT_HOME/.local/state/spillway"; ROUTES="$AGENT_HOME/.config/spillway/traefik/routes"
  CONF="$SPILLWAY_ETC/environment.conf"
  M="$BATS_TEST_DIRNAME/../migrations/0003-workspaces.sh"
  mkdir -p "$STUB" "$STATE/envs" "$ROUTES" "$SPILLWAY_ETC" "$AGENT_HOME/.claude/skills/spillway-env" \
    "$AGENT_HOME/.claude/skills/spillway-workspace"
  # Stub runuser: log the call, drop "-u <user> --", exec the rest.
  printf '#!/bin/sh\necho "$*" >> "%s/runuser.log"\nshift 3\nexec "$@"\n' "$T" > "$STUB/runuser"
  # Stub podman: log the call; the leftovers listed in $T/objects.
  cat > "$STUB/podman" <<STUBEOF
#!/bin/sh
echo "\$*" >> "$T/podman.log"
case "\$*" in "ps -a "*|"volume ls "*|"network ls "*) cat "$T/objects" ;; esac
STUBEOF
  printf 'left-a env-a_db_1 "" ""\n' > "$T/objects"
  chmod +x "$STUB"/*
  export AGENT_PATH="$STUB:$PATH" PATH="$STUB:$PATH"
  local s
  for s in a b; do make_worktree "$s"; done
  printf 'REPO=/r\nBRANCH=gone\nWORKTREE=%s\nHOST=gone.dev.example.com\n' "$T/wt/gone" > "$STATE/envs/gone.env"
  touch "$ROUTES/_defaults.yml" "$ROUTES/env-gone.yml" "$AGENT_HOME/.claude/skills/spillway-workspace/SKILL.md"
  printf 'MAX_ENVS=6\n# a comment\nSPILLWAY_ROOT=/srv/x\nEDGE_NETWORK=edge-test\n' > "$CONF"
  : > "$SPILLWAY_ETC/root-password-rotated"
  chmod 644 "$SPILLWAY_ETC/root-password-rotated"; chmod 600 "$CONF"; chmod 700 "$SPILLWAY_ETC"
  printf 'export DEV_DOMAIN=dev.example.com\nexport SPILLWAY_OPERATOR="Jane Doe"\nexport PATH="$HOME/bin:$PATH"\nalias x=y\n' > "$AGENT_HOME/.bashrc"
}

make_worktree() { # <slug>: a worktree with the renamed hook, its old state file and route
  mkdir -p "$T/wt/$1/.spillway"
  cat > "$T/wt/$1/.spillway/workspace.sh" <<'HOOK'
#!/bin/sh
echo "$1 $SPILLWAY_WORKSPACE_SLUG $SPILLWAY_WORKSPACE_NAME $SPILLWAY_WORKSPACE_URL env=$SPILLWAY_ENV_NAME $SPILLWAY_EDGE_NETWORK" >> "$HOME/hook.log"
[ ! -e "$HOME/fail-$1-$SPILLWAY_WORKSPACE_SLUG" ]
HOOK
  chmod +x "$T/wt/$1/.spillway/workspace.sh"
  printf 'REPO=/r\nBRANCH=%s\nWORKTREE=%s\nHOST=%s.dev.example.com\nCREATED=x\n' "$1" "$T/wt/$1" "$1" > "$STATE/envs/$1.env"
  touch "$ROUTES/env-$1.yml"
}

answers() { printf 'dev-server-1\ndev.example.com\nJane Doe\n'; }
apply() { answers | bash "$M" apply; }
# snapshot -> path, mode and content hash of everything the migration may touch
snapshot() { (cd "$T" && find home etc wt -printf '%p %m %l\n' | sort; find home etc wt -type f -exec sha256sum {} + | sort); }

@test "0003 plan: lists every step, warns about the databases and hooks, changes nothing" {
  local before; before=$(snapshot)
  run bash "$M" plan
  [ "$status" -eq 0 ]
  [[ "$output" == *"rename-key MAX_ENVS MAX_WORKSPACES"* ]]
  [[ "$output" == *"add-key ENV_NAME"*"asked to the operator"* ]]
  [[ "$output" == *"stop env-a "* && "$output" == *"start ws-b"* ]]
  [[ "$output" == *"mv $STATE/envs/a.env $STATE/workspaces/a.workspace"* ]]
  [[ "$output" == *"warning: 2 live workspace(s) will be recreated with an EMPTY database"* ]]
  [[ "$output" == *"remove-exports"* ]]
  [ "$(snapshot)" = "$before" ]
  [ ! -e "$T/podman.log" ]
}

@test "0003 apply: environment.conf, modes, answers asked" {
  run apply
  [ "$status" -eq 0 ]
  [ "$(cat "$CONF")" = "MAX_WORKSPACES=6
# a comment
SPILLWAY_ROOT=/srv/x
EDGE_NETWORK=edge-test
ENV_NAME=dev-server-1
DEV_DOMAIN=dev.example.com
SPILLWAY_OPERATOR=Jane Doe
MAX_WORKSPACES_CEILING=6
AUTO_UPDATE=patch
MAX_RUNS=1
MAX_RUNS_CEILING=4" ]
  [ "$(stat -c %a "$SPILLWAY_ETC" "$CONF" "$SPILLWAY_ETC/root-password-rotated" | tr '\n' ' ')" = "755 644 600 " ]
  [ "$(ls -A "$SPILLWAY_ETC" | wc -l)" -eq 2 ]   # no temporary file left
}

@test "0003 apply: workspaces stopped under the old names, started under the new ones" {
  run apply
  [ "$status" -eq 0 ]
  [ "$(cat "$AGENT_HOME/hook.log")" = "down a env-a https://a.dev.example.com env=env-a edge-test
down b env-b https://b.dev.example.com env=env-b edge-test
up a ws-a https://a.dev.example.com env=dev-server-1 edge-test
up b ws-b https://b.dev.example.com env=dev-server-1 edge-test" ]
  [ ! -e "$STATE/envs" ]
  [ "$(ls "$STATE/workspaces" | tr '\n' ' ')" = "a.workspace b.workspace gone.workspace " ]
  grep -qx "WORKTREE=$T/wt/a" "$STATE/workspaces/a.workspace"
  [ "$(ls "$ROUTES" | tr '\n' ' ')" = "_defaults.yml ws-a.yml ws-b.yml " ]
  grep -q 'http://ws-a-web:80' "$ROUTES/ws-a.yml"
  grep -q '^rm -f left-a$' "$T/podman.log"
  grep -q '^volume rm left-a$' "$T/podman.log"
  grep -q '^network rm left-a$' "$T/podman.log"
  [ -d "$T/wt/a" ]
}

@test "0003 apply: each workspace removes its own objects only" {
  make_worktree a-2
  printf '%s\n' 'i1 env-a-web "" ""' 'i2 env-a-2-web "" ""' 'i3 env-a-2_db_1 "" ""' 'i4 env-ab-web "" ""' \
    'i5 env-a-job "" "other"' 'i6 env-a-infra "infra" ""' 'i7 custom "" "a"' > "$T/objects"
  run apply
  [ "$status" -eq 0 ]
  [ "$(grep '^rm -f' "$T/podman.log" | sort)" = "rm -f i1 i7
rm -f i2 i3" ]
}

@test "0003 apply: the route is the one spillway-env writes" {
  apply >/dev/null 2>&1
  source "$BATS_TEST_DIRNAME/../bin/spillway-env.sh"
  [ "$(cat "$ROUTES/ws-a.yml")" = "$(route_yaml a a.dev.example.com)" ]
}

@test "0003 apply: exports leave .bashrc (backed up), the rest stays; old skill removed" {
  cp "$AGENT_HOME/.bashrc" "$T/bashrc.orig"
  run apply
  [ "$status" -eq 0 ]
  [ "$(cat "$AGENT_HOME/.bashrc")" = 'export PATH="$HOME/bin:$PATH"
alias x=y' ]
  cmp "$AGENT_HOME"/.bashrc.bak-spillway-* "$T/bashrc.orig"
  [ ! -e "$AGENT_HOME/.claude/skills/spillway-env" ]
  [ -e "$AGENT_HOME/.claude/skills/spillway-workspace/SKILL.md" ]
}

@test "0003 apply: an export line that sets something else too is kept and reported" {
  echo 'export DEV_DOMAIN=dev.example.com OTHER=1' > "$AGENT_HOME/.bashrc"
  run apply
  [ "$status" -eq 0 ]
  grep -q 'OTHER=1' "$AGENT_HOME/.bashrc"
  [[ "$output" == *"still sets DEV_DOMAIN"* ]]
}

@test "0003 apply: the old skill stays while the new one is not installed" {
  rm -r "$AGENT_HOME/.claude/skills/spillway-workspace"
  run apply
  [ "$status" -eq 0 ]
  [ -d "$AGENT_HOME/.claude/skills/spillway-env" ]
  [[ "$output" == *"run spillway-update"* ]]
}

@test "0003 apply: a second run asks nothing and changes nothing" {
  apply >/dev/null 2>&1
  local before; before=$(snapshot)
  : > "$T/podman.log"
  run bash -c "bash '$M' apply </dev/null"
  [ "$status" -eq 0 ]
  # only a reminder about the workspace whose worktree is gone
  [ "$output" = "note: gone has no worktree any more ($T/wt/gone), not started" ]
  [ "$(snapshot)" = "$before" ]
  [ ! -s "$T/podman.log" ]
  run bash "$M" plan
  [ "$status" -eq 0 ]; [ -z "$output" ]
}

@test "0003 apply: resumes a workspace that was stopped but not started" {
  mkdir "$STATE/workspaces"
  mv "$STATE/envs/a.env" "$STATE/workspaces/a.workspace"; rm "$ROUTES/env-a.yml"
  run apply
  [ "$status" -eq 0 ]
  grep -q '^up a ws-a ' "$AGENT_HOME/hook.log"
  run ! grep -q '^down a ' "$AGENT_HOME/hook.log"
  [ -e "$ROUTES/ws-a.yml" ]
}

@test "0003 apply: an unrenamed hook still beside the new one is used to stop" {
  printf '#!/bin/sh\necho "old $1 $SPILLWAY_ENV_NAME" >> "$HOME/hook.log"\n' > "$T/wt/a/.spillway/env.sh"
  chmod +x "$T/wt/a/.spillway/env.sh"
  run apply
  [ "$status" -eq 0 ]
  grep -qx 'old down env-a' "$AGENT_HOME/hook.log"
  run ! grep -q '^down a ' "$AGENT_HOME/hook.log"
}

@test "0003 apply: failing hooks are reported and do not stop the others" {
  touch "$AGENT_HOME/fail-down-a" "$AGENT_HOME/fail-up-a"
  run apply
  [ "$status" -eq 0 ]
  [[ "$output" == *"hook 'down' failed for a"* && "$output" == *"hook 'up' failed for a"* ]]
  [ ! -e "$ROUTES/ws-a.yml" ]
  [ -e "$ROUTES/ws-b.yml" ]
  [ -e "$STATE/workspaces/a.workspace" ]
}

@test "0003 check: refuses while a live workspace has no .spillway/workspace.sh, nothing changed" {
  mv "$T/wt/b/.spillway/workspace.sh" "$T/wt/b/.spillway/env.sh"
  local before; before=$(snapshot)
  run bash "$M" check
  [ "$status" -ne 0 ]
  [[ "$output" == *"b: "*"workspace.sh missing"* ]]
  run apply
  [ "$status" -ne 0 ]
  [ "$(snapshot)" = "$before" ]
}

@test "0003 check: passes on the fixture; refuses an invalid value already in the file" {
  run bash "$M" check
  [ "$status" -eq 0 ]
  echo 'ENV_NAME="dev-server-1"' >> "$CONF"
  run bash "$M" check
  [ "$status" -ne 0 ]; [[ "$output" == *"invalid value for ENV_NAME"* ]]
}

@test "0003 apply: invalid answers are asked again; no answer changes nothing" {
  run bash -c "printf 'Bad Name\ndev-server-1\nnodots\ndev.example.com\nJane Doe\n' | bash '$M' apply"
  [ "$status" -eq 0 ]
  [[ "$output" == *"invalid value for ENV_NAME"* && "$output" == *"invalid value for DEV_DOMAIN"* ]]
  grep -qx 'ENV_NAME=dev-server-1' "$CONF"
}

@test "0003 apply: stopped at the questions, nothing has changed" {
  local before; before=$(snapshot)
  run bash -c "echo dev-server-1 | bash '$M' apply"
  [ "$status" -ne 0 ]
  [ "$(snapshot)" = "$before" ]
}

@test "0003 apply: missing environment.conf is created; values already there are not asked" {
  rm "$CONF"
  run apply
  [ "$status" -eq 0 ]
  grep -qx 'MAX_WORKSPACES=4' "$CONF"; grep -qx 'MAX_WORKSPACES_CEILING=4' "$CONF"
  [ "$(stat -c %a "$CONF")" = 644 ]
}

@test "0003 apply: MAX_ENVS is dropped when MAX_WORKSPACES is already set" {
  printf 'MAX_ENVS=6\nMAX_WORKSPACES=2\n' > "$CONF"
  run apply
  [ "$status" -eq 0 ]
  run ! grep -q MAX_ENVS "$CONF"
  [ "$(grep '^MAX_WORKSPACES=' "$CONF")" = MAX_WORKSPACES=2 ]
}

@test "0003: the home is only touched through runuser -u <agent>" {
  apply >/dev/null 2>&1
  [ "$(cut -d' ' -f1-3 "$T/runuser.log" | sort -u)" = "-u agent --" ]
  grep -q 'agent-check$' "$T/runuser.log"; grep -q 'agent-apply$' "$T/runuser.log"
}

@test "0003 then 0004 through spillway-migrate apply on a terminal: questions answered, layout v4" {
  export SPILLWAY_TEST_MODE=1 SPILLWAY_ALLOW_NON_ROOT=1 SPILLWAY_FORCE_PATH="$PATH" SPILLWAY_AGENT_PATH="$PATH"
  export SPILLWAY_MIGRATIONS_DIR="$T/migrations" SPILLWAY_MIGRATE_LOG="$T/log/migrations.log" SPILLWAY_LOCK_DIR="$T/run"
  export SPILLWAY_AGENT_USER="$AGENT_USER" SPILLWAY_AGENT_HOME="$AGENT_HOME"
  mkdir "$SPILLWAY_MIGRATIONS_DIR"; cp "$BATS_TEST_DIRNAME"/../migrations/000[1-4]-*.sh "$SPILLWAY_MIGRATIONS_DIR/"
  echo 2 > "$SPILLWAY_ETC/layout-version"
  run python3 - "$BATS_TEST_DIRNAME/../bin/spillway-migrate.sh" <<'PY'
import os, pty, sys
pid, fd = pty.fork()
if pid == 0:
    os.execvp("bash", ["bash", sys.argv[1], "apply"])
# Answer each question only once it is displayed.
steps = [(b"[y/N]", b"y\n"), (b"ENV_NAME, ", b"dev-server-1\n"),
         (b"DEV_DOMAIN, ", b"dev.example.com\n"), (b"SPILLWAY_OPERATOR, ", b"Jane Doe\n")]
out, pos = b"", 0
while True:
    try:
        chunk = os.read(fd, 4096)
    except OSError:
        break
    if not chunk:
        break
    out += chunk
    if steps and steps[0][0] in out[pos:]:
        pos = len(out)
        os.write(fd, steps.pop(0)[1])
_, status = os.waitpid(pid, 0)
sys.stdout.buffer.write(out)
sys.exit(os.waitstatus_to_exitcode(status))
PY
  [ "$status" -eq 0 ]
  [ "$(cat "$SPILLWAY_ETC/layout-version")" = 4 ]
  grep -qx 'SPILLWAY_OPERATOR=Jane Doe' "$CONF"; grep -qx 'SPILLWAY_ENV_NAME=dev-server-1' "$CONF"
  grep -qx 'SPILLWAY_MAX_WORKSPACES=6' "$CONF"; run ! grep -vE '^(#|SPILLWAY_)' "$CONF"
  [ -e "$ROUTES/ws-a.yml" ]
  grep -q 'end 3 ok (layout v3)' "$SPILLWAY_MIGRATE_LOG"; grep -q 'end 4 ok (layout v4)' "$SPILLWAY_MIGRATE_LOG"
}
