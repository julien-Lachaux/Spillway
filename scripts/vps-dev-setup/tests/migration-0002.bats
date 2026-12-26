#!/usr/bin/env bats
# Tests for migrations/0002-project-folders.sh on a throwaway HOME with a fixture
# of the v1 layout: two clones under ~/repos, worktrees under ~/worktrees (one with
# an env state file, one without), fake ~/.claude/projects and ~/.claude.json, and a
# stub project hook. plan changes nothing; apply migrates; a second apply is a no-op;
# check refuses on a dirty worktree, an open cwd, duplicate project names and a
# conflicting existing project.

bats_require_minimum_version 1.5.0

mig_setup() {
  export HOME="$BATS_TEST_TMPDIR/home"
  export SPILLWAY_ROOT="$BATS_TEST_TMPDIR/root"
  export LIMITS_FILE="$BATS_TEST_TMPDIR/limits"
  unset EDGE_NETWORK
  mkdir -p "$HOME/repos/github/owner" "$HOME/worktrees" "$SPILLWAY_ROOT"
  git init -q -b main "$BATS_TEST_TMPDIR/origin"
  mkdir -p "$BATS_TEST_TMPDIR/origin/.spillway"
  printf '#!/bin/sh\necho "$1 $SPILLWAY_ENV_SLUG" >> "$HOME/hook.log"\necho "$SPILLWAY_EDGE_NETWORK" >> "$HOME/edge.log"\n' > "$BATS_TEST_TMPDIR/origin/.spillway/env.sh"
  chmod +x "$BATS_TEST_TMPDIR/origin/.spillway/env.sh"
  git -C "$BATS_TEST_TMPDIR/origin" add . && git -C "$BATS_TEST_TMPDIR/origin" -c user.name=t -c user.email=t@t commit -qm init
  # project A: clone + two worktrees (wa has an env state file, wb has none)
  git clone -q "$BATS_TEST_TMPDIR/origin" "$HOME/repos/github/owner/proj-a"
  git -C "$HOME/repos/github/owner/proj-a" worktree add -q -b wa "$HOME/worktrees/proj-a/wa"
  git -C "$HOME/repos/github/owner/proj-a" worktree add -q -b wb "$HOME/worktrees/proj-a/wb"
  mkdir -p "$HOME/.local/state/spillway/envs"
  printf 'REPO=%s\nBRANCH=wa\nWORKTREE=%s\nHOST=wa.dev.example.com\n' \
    "$HOME/repos/github/owner/proj-a" "$HOME/worktrees/proj-a/wa" > "$HOME/.local/state/spillway/envs/wa.env"
  # project B: plain clone on another forge
  mkdir -p "$HOME/repos/gitlab/owner"
  git clone -q "$BATS_TEST_TMPDIR/origin" "$HOME/repos/gitlab/owner/proj-b"
  # fake Claude Code history keyed by the old paths
  enc_a=$(python3 -c 'import re,sys; print(re.sub(r"[^A-Za-z0-9]","-",sys.argv[1]))' "$HOME/repos/github/owner/proj-a")
  enc_wa=$(python3 -c 'import re,sys; print(re.sub(r"[^A-Za-z0-9]","-",sys.argv[1]))' "$HOME/worktrees/proj-a/wa")
  mkdir -p "$HOME/.claude/projects/$enc_a" "$HOME/.claude/projects/$enc_wa"
  printf '{"projects":{"%s":{},"%s":{}}}' "$HOME/repos/github/owner/proj-a" "$HOME/worktrees/proj-a/wa" > "$HOME/.claude.json"
  cp "$HOME/.claude.json" "$BATS_TEST_TMPDIR/claude.json.orig"
  M="$BATS_TEST_DIRNAME/../migrations/0002-project-folders.sh"
}

@test "0002 plan: lists every move and changes nothing" {
  mig_setup
  run bash "$M" plan
  [ "$status" -eq 0 ]
  [[ "$output" == *"mv $HOME/repos/github/owner/proj-a $SPILLWAY_ROOT/proj-a/repo"* ]]
  [[ "$output" == *"mv $HOME/repos/gitlab/owner/proj-b $SPILLWAY_ROOT/proj-b/repo"* ]]
  [[ "$output" == *"mv $HOME/worktrees/proj-a/wa $SPILLWAY_ROOT/proj-a/worktrees/wa"* ]]
  [[ "$output" == *"rewrite $HOME/.local/state/spillway/envs/wa.env"* ]]
  [ -d "$HOME/repos/github/owner/proj-a" ]
  [ ! -d "$SPILLWAY_ROOT/proj-a" ]
}

@test "0002 apply: moves clones and worktrees, rewrites state, re-runs the hook, renames history" {
  mig_setup
  run bash "$M" apply
  [ "$status" -eq 0 ]
  [ -d "$SPILLWAY_ROOT/proj-a/repo" ]
  [ -d "$SPILLWAY_ROOT/proj-b/repo" ]
  [ -d "$SPILLWAY_ROOT/proj-a/worktrees/wa" ]
  [ -d "$SPILLWAY_ROOT/proj-a/worktrees/wb" ]
  [ -d "$SPILLWAY_ROOT/proj-a/briefs" ]
  git -C "$SPILLWAY_ROOT/proj-a/repo" worktree list --porcelain | grep -q "worktree $SPILLWAY_ROOT/proj-a/worktrees/wa"
  grep -q "^REPO=$SPILLWAY_ROOT/proj-a/repo$" "$HOME/.local/state/spillway/envs/wa.env"
  grep -q "^WORKTREE=$SPILLWAY_ROOT/proj-a/worktrees/wa$" "$HOME/.local/state/spillway/envs/wa.env"
  grep -q '^up wa$' "$HOME/hook.log"
  new_enc=$(python3 -c 'import re,sys; print(re.sub(r"[^A-Za-z0-9]","-",sys.argv[1]))' "$SPILLWAY_ROOT/proj-a/repo")
  [ -d "$HOME/.claude/projects/$new_enc" ]
  grep -q "\"$SPILLWAY_ROOT/proj-a/repo\"" "$HOME/.claude.json"
  # one backup for the whole run, holding the state from before the run
  local baks=("$HOME"/.claude.json.bak-spillway-*)
  [ "${#baks[@]}" -eq 1 ]
  cmp -s "${baks[0]}" "$BATS_TEST_TMPDIR/claude.json.orig"
  [ ! -d "$HOME/repos" ]
  [ ! -d "$HOME/worktrees" ]
}

@test "0002 apply: a second run is a no-op" {
  mig_setup
  bash "$M" apply >/dev/null 2>&1
  run bash "$M" apply
  [ "$status" -eq 0 ]
  [ -d "$SPILLWAY_ROOT/proj-a/repo" ]
}

@test "0002 check: refuses on a dirty worktree" {
  mig_setup
  echo x > "$HOME/worktrees/proj-a/wa/dirty.txt"
  run bash "$M" check
  [ "$status" -ne 0 ]
  [[ "$output" == *"dirty worktree"* ]]
}

@test "0002 check: refuses when a process cwd is inside the old folders" {
  mig_setup
  run bash -c "cd '$HOME/repos/github/owner/proj-a' && bash '$M' check"
  [ "$status" -ne 0 ]
  [[ "$output" == *"working directory"* ]]
}

@test "0002 check: refuses on duplicate project names across forges" {
  mig_setup
  git clone -q "$BATS_TEST_TMPDIR/origin" "$HOME/repos/gitlab/owner/proj-a"
  run bash "$M" check
  [ "$status" -ne 0 ]
  [[ "$output" == *"share a project name"* ]]
}

@test "0002 check: refuses when <root>/<project> exists with a different origin" {
  mig_setup
  git init -q "$SPILLWAY_ROOT/proj-a/repo"
  git -C "$SPILLWAY_ROOT/proj-a/repo" remote add origin git@github-other:x/y.git
  run bash "$M" check
  [ "$status" -ne 0 ]
  [[ "$output" == *"different origin"* ]]
}

@test "0002 apply: EDGE_NETWORK comes from the conf file (runs under env -i), default edge" {
  mig_setup
  printf 'EDGE_NETWORK=edge-test\n' > "$LIMITS_FILE"
  run bash "$M" apply
  [ "$status" -eq 0 ]
  [ "$(cat "$HOME/edge.log")" = edge-test ]
}

@test "0002 apply: without EDGE_NETWORK in the conf file the hook gets edge" {
  mig_setup
  run bash "$M" apply
  [ "$status" -eq 0 ]
  [ "$(cat "$HOME/edge.log")" = edge ]
}

@test "0002 plan: warns that live environments are restarted and their project hook runs as the agent" {
  mig_setup
  run bash "$M" plan
  [ "$status" -eq 0 ]
  [[ "$output" == *"restart wa"* ]]
  [[ "$output" == *"warning: 1 live environment(s) whose worktree moves will be restarted"* ]]
  [[ "$output" == *"project's own .spillway/env.sh up hook"*"runs as $(id -un)"* ]]
}

@test "0002 plan: says when no hook will run" {
  mig_setup
  rm "$HOME/.local/state/spillway/envs/wa.env"
  run bash "$M" plan
  [ "$status" -eq 0 ]
  [[ "$output" == *"no live environment to restart"* ]]
}

@test "0002 check: refuses when python3 is missing from PATH" {
  mig_setup
  local d="$BATS_TEST_TMPDIR/nopy" c
  mkdir -p "$d"
  for c in git find sed readlink; do ln -s "$(command -v "$c")" "$d/$c"; done
  run env PATH="$d" "$(command -v bash)" "$M" check
  [ "$status" -ne 0 ]
  [[ "$output" == *"missing command: python3"* ]]
}
