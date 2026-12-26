#!/usr/bin/env bats
# Tests for bin/spillway-group.sh: pure helpers, create, and the move lifecycle on
# a throwaway HOME/root with a live workspace (state rewritten, hook re-run,
# git worktrees relinked, Claude Code history renamed), --dry-run, --root, and the
# preconditions (cwd inside the project, dirty worktree).

bats_require_minimum_version 1.5.0

setup() {
  export HOME="$BATS_TEST_TMPDIR/home"; mkdir -p "$HOME"
  export SPILLWAY_ROOT="$BATS_TEST_TMPDIR/root"
  export SPILLWAY_LIMITS_FILE="$BATS_TEST_TMPDIR/limits"
  export SPILLWAY_STATE_DIR="$HOME/state"
  export SPILLWAY_LAYOUT_VERSION_FILE="$BATS_TEST_TMPDIR/lv" SPILLWAY_MIGRATE_LOCK_FILE="$BATS_TEST_TMPDIR/lock"
  printf '6\n' > "$SPILLWAY_LAYOUT_VERSION_FILE"
  SG="$BATS_TEST_DIRNAME/../bin/spillway-group.sh"
  # shellcheck source=../bin/spillway-group.sh
  source "$SG"
  # an origin repo with a stub project hook
  git init -q -b main "$BATS_TEST_TMPDIR/origin"
  mkdir -p "$BATS_TEST_TMPDIR/origin/.spillway"
  printf '#!/bin/sh\necho "$1 $SPILLWAY_WORKSPACE_SLUG $SPILLWAY_WORKSPACE_NAME $SPILLWAY_ENV_NAME" >> "$HOME/hook.log"\nenv | grep ^SPILLWAY_CONTAINER_ > "$HOME/hook.env"\n' > "$BATS_TEST_TMPDIR/origin/.spillway/workspace.sh"
  chmod +x "$BATS_TEST_TMPDIR/origin/.spillway/workspace.sh"
  git -C "$BATS_TEST_TMPDIR/origin" add . && git -C "$BATS_TEST_TMPDIR/origin" -c user.name=t -c user.email=t@t commit -qm init
}

make_project() { # <name> — a project at the root with a live workspace and a bare worktree
  local name=$1
  git clone -q "$BATS_TEST_TMPDIR/origin" "$SPILLWAY_ROOT/$name/repo"
  install -d "$SPILLWAY_ROOT/$name/worktrees" "$SPILLWAY_ROOT/$name/briefs"
  git -C "$SPILLWAY_ROOT/$name/repo" worktree add -q -b "wt-$name" "$SPILLWAY_ROOT/$name/worktrees/wt-$name" 2>/dev/null
  git -C "$SPILLWAY_ROOT/$name/repo" worktree add -q -b "bare-$name" "$SPILLWAY_ROOT/$name/worktrees/bare-$name" 2>/dev/null
  mkdir -p "$SPILLWAY_STATE_DIR"
  printf 'REPO=%s\nBRANCH=wt-%s\nWORKTREE=%s\nHOST=wt-%s.dev.example.com\n' \
    "$SPILLWAY_ROOT/$name/repo" "$name" "$SPILLWAY_ROOT/$name/worktrees/wt-$name" "$name" > "$SPILLWAY_STATE_DIR/wt-$name.workspace"
}

@test "valid_name, project_dir, ref_of, resolve_project" {
  valid_name demo && valid_name a.b-c_1
  run ! valid_name "a/b"; run ! valid_name ".."; run ! valid_name "a..b"; run ! valid_name ""
  [ "$(project_dir /r g p)" = "/r/g/p" ]
  [ "$(project_dir /r "" p)" = "/r/p" ]
  make_project demo
  [ "$(resolve_project "$SPILLWAY_ROOT" demo)" = "$SPILLWAY_ROOT/demo" ]
  [ "$(ref_of "$SPILLWAY_ROOT" "$SPILLWAY_ROOT/demo")" = "demo" ]
  mkdir -p "$SPILLWAY_ROOT/grp"; touch "$SPILLWAY_ROOT/grp/.spillway-group"
  git clone -q "$BATS_TEST_TMPDIR/origin" "$SPILLWAY_ROOT/grp/demo/repo"
  [ "$(resolve_project "$SPILLWAY_ROOT" grp/demo)" = "$SPILLWAY_ROOT/grp/demo" ]
  [ "$(ref_of "$SPILLWAY_ROOT" "$SPILLWAY_ROOT/grp/demo")" = "grp/demo" ]
  run resolve_project "$SPILLWAY_ROOT" demo
  [ "$status" -ne 0 ]; [[ "$output" == *"ambiguous"* && "$output" == *"grp/demo"* ]]
}

@test "create: idempotent, refuses a project name, refuses nesting" {
  run bash "$SG" create grp; [ "$status" -eq 0 ]
  [ -f "$SPILLWAY_ROOT/grp/.spillway-group" ]
  run bash "$SG" create grp; [ "$status" -eq 0 ]   # idempotent
  make_project grp
  run bash "$SG" create grp
  [ "$status" -ne 0 ]; [[ "$output" == *"already a project"* ]]
  run bash "$SG" create a/b
  [ "$status" -ne 0 ]
}

@test "ls lists root projects and groups" {
  make_project demo
  run bash "$SG" create grp
  make_project_in_group() { git clone -q "$BATS_TEST_TMPDIR/origin" "$SPILLWAY_ROOT/grp/demo/repo"; }
  make_project_in_group
  run bash "$SG" ls
  [ "$status" -eq 0 ]
  [[ "$output" == *"demo"* && "$output" == *"grp/demo"* ]]
}

@test "move: relocates the project, relinks worktrees, state, hook and Claude history" {
  make_project demo
  # fake Claude Code history keyed by the old paths
  old_enc=$(python3 -c 'import re,sys; print(re.sub(r"[^A-Za-z0-9]","-",sys.argv[1]))' "$SPILLWAY_ROOT/demo/repo")
  old_wt_enc=$(python3 -c 'import re,sys; print(re.sub(r"[^A-Za-z0-9]","-",sys.argv[1]))' "$SPILLWAY_ROOT/demo/worktrees/wt-demo")
  mkdir -p "$HOME/.claude/projects/$old_enc" "$HOME/.claude/projects/$old_wt_enc"
  printf '{"projects":{"%s":{},"%s":{}}}' "$SPILLWAY_ROOT/demo/repo" "$SPILLWAY_ROOT/demo/worktrees/wt-demo" > "$HOME/.claude.json"
  cp "$HOME/.claude.json" "$BATS_TEST_TMPDIR/claude.json.orig"
  run bash "$SG" create grp
  # the project's own limits, declared in the live workspace's worktree (committed: not dirty)
  local wt="$SPILLWAY_ROOT/demo/worktrees/wt-demo"
  printf '[workspace.limits]\npids = 99\n' > "$wt/.spillway/project.toml"
  git -C "$wt" add . && git -C "$wt" -c user.name=t -c user.email=t@t commit -qm limits
  echo 'SPILLWAY_ENV_NAME=dev-server-1' > "$SPILLWAY_LIMITS_FILE"
  run bash "$SG" move demo grp
  [ "$status" -eq 0 ]
  [ -d "$SPILLWAY_ROOT/grp/demo/repo" ]
  [ ! -d "$SPILLWAY_ROOT/demo" ]
  # git worktree list points at the new paths
  git -C "$SPILLWAY_ROOT/grp/demo/repo" worktree list --porcelain | grep -q "worktree $SPILLWAY_ROOT/grp/demo/worktrees/wt-demo"
  # state rewritten
  grep -q "^REPO=$SPILLWAY_ROOT/grp/demo/repo$" "$SPILLWAY_STATE_DIR/wt-demo.workspace"
  grep -q "^WORKTREE=$SPILLWAY_ROOT/grp/demo/worktrees/wt-demo$" "$SPILLWAY_STATE_DIR/wt-demo.workspace"
  # hook re-run for the live workspace
  grep -q '^up wt-demo ws-wt-demo dev-server-1$' "$HOME/hook.log"
  [ "$(grep -c . "$HOME/hook.env")" -eq 4 ]
  grep -qx 'SPILLWAY_CONTAINER_CPUS=1' "$HOME/hook.env"
  grep -qx 'SPILLWAY_CONTAINER_PIDS=99' "$HOME/hook.env"
  # Claude history renamed (folders + json keys), json backed up
  new_enc=$(python3 -c 'import re,sys; print(re.sub(r"[^A-Za-z0-9]","-",sys.argv[1]))' "$SPILLWAY_ROOT/grp/demo/repo")
  [ -d "$HOME/.claude/projects/$new_enc" ]
  local baks=("$HOME"/.claude.json.bak-spillway-*)
  [ "${#baks[@]}" -eq 1 ]
  cmp -s "${baks[0]}" "$BATS_TEST_TMPDIR/claude.json.orig"
  grep -q "\"$SPILLWAY_ROOT/grp/demo/repo\"" "$HOME/.claude.json"
}

@test "move --root moves the project back" {
  make_project demo
  bash "$SG" create grp >/dev/null 2>&1
  bash "$SG" move demo grp >/dev/null 2>&1
  run bash "$SG" move grp/demo --root
  [ "$status" -eq 0 ]
  [ -d "$SPILLWAY_ROOT/demo/repo" ]
  [ ! -d "$SPILLWAY_ROOT/grp/demo" ]
}

@test "move --dry-run prints the plan and changes nothing" {
  make_project demo
  bash "$SG" create grp >/dev/null 2>&1
  run bash "$SG" move demo grp --dry-run
  [ "$status" -eq 0 ]
  [[ "$output" == *"mv $SPILLWAY_ROOT/demo $SPILLWAY_ROOT/grp/demo"* ]]
  [[ "$output" == *"rewrite $SPILLWAY_STATE_DIR/wt-demo.workspace"* ]]
  [ -d "$SPILLWAY_ROOT/demo/repo" ]
  grep -q "^REPO=$SPILLWAY_ROOT/demo/repo$" "$SPILLWAY_STATE_DIR/wt-demo.workspace"
}

@test "move: refused when a process has its cwd inside the project" {
  make_project demo
  bash "$SG" create grp >/dev/null 2>&1
  run bash -c "cd '$SPILLWAY_ROOT/demo' && bash '$SG' move demo grp"
  [ "$status" -ne 0 ]
  [[ "$output" == *"working directory inside"* ]]
}

@test "move: refused on a dirty worktree unless --allow-dirty" {
  make_project demo
  bash "$SG" create grp >/dev/null 2>&1
  echo dirty >> "$SPILLWAY_ROOT/demo/worktrees/wt-demo/f"
  run bash "$SG" move demo grp
  [ "$status" -ne 0 ]
  [[ "$output" == *"dirty worktree"* ]]
  run bash "$SG" move demo grp --allow-dirty
  [ "$status" -eq 0 ]
  [ -d "$SPILLWAY_ROOT/grp/demo/repo" ]
}

@test "move: target with a different origin is refused" {
  make_project demo
  bash "$SG" create grp >/dev/null 2>&1
  bash "$SG" move demo grp >/dev/null 2>&1
  bash "$SG" create other >/dev/null 2>&1
  git init -q "$SPILLWAY_ROOT/other/demo/repo"
  git -C "$SPILLWAY_ROOT/other/demo/repo" remote add origin git@github-other:a/other.git
  run bash "$SG" move grp/demo other
  [ "$status" -ne 0 ]
  [[ "$output" == *"different origin"* ]]
}
