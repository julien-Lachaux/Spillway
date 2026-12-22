#!/usr/bin/env bats
bats_require_minimum_version 1.5.0
# Unit tests for the pure helpers of spillway-env.sh (no Podman, no network).

setup() {
  export DEV_DOMAIN=dev.example.com
  # shellcheck source=../bin/spillway-env.sh
  source "$BATS_TEST_DIRNAME/../bin/spillway-env.sh"
}

@test "slugify: lowercase, slashes and underscores become dashes" {
  [ "$(slugify feature/Dark_Mode)" = "feature-dark-mode" ]
  [ "$(slugify fix-bug-13)" = "fix-bug-13" ]
}

@test "slugify: collapses and trims separators" {
  [ "$(slugify '--a//b..c--')" = "a-b-c" ]
}

@test "slugify: long names are cut and get a hash suffix" {
  local long="feature/a-very-long-branch-name-that-goes-way-beyond-the-limit-of-labels"
  run slugify "$long"
  [ ${#output} -le 40 ]
  [[ "$output" =~ ^[a-z0-9-]+-[0-9a-f]{6}$ ]]
}

@test "slugify: two long branches sharing a prefix do not collide" {
  local p="feature/a-very-long-branch-name-that-goes-way-beyond-the-limit"
  [ "$(slugify "$p-one")" != "$(slugify "$p-two")" ]
}

@test "slugify: a name with no usable character still gets a slug" {
  run slugify "___"
  [[ "$output" =~ ^[0-9a-f]{6}$ ]]
}

@test "slugify: result is a valid DNS label" {
  for b in main "Feature/ÉTÉ-2026" "release/v1.2.3" "x"; do
    s=$(slugify "$b")
    [[ "$s" =~ ^[a-z0-9]([a-z0-9-]*[a-z0-9])?$ ]]
    [ ${#s} -le 63 ]
  done
}

@test "route_yaml: router, host rule and upstream follow the contract" {
  run route_yaml dark-mode dark-mode.dev.example.fr
  [[ "$output" == *'rule: "Host(`dark-mode.dev.example.fr`)"'* ]]
  [[ "$output" == *'url: "http://env-dark-mode-web:80"'* ]]
  [[ "$output" == *"env-dark-mode:"* ]]
}

@test "route_yaml: output is valid YAML" {
  command -v python3 >/dev/null || skip "python3 missing"
  python3 -c 'import yaml' 2>/dev/null || skip "PyYAML missing"
  route_yaml s s.dev.example.fr | python3 -c 'import sys, yaml; yaml.safe_load(sys.stdin)'
}

@test "max_envs: default when the file is missing" {
  [ "$(max_envs /nonexistent)" = "4" ]
}

@test "max_envs: reads MAX_ENVS, ignores junk" {
  f="$BATS_TEST_TMPDIR/limits"
  printf 'MAX_ENVS=7\nMAX_ENVS=abc\n# MAX_ENVS=99\n' > "$f"
  [ "$(max_envs "$f")" = "7" ]
}

# --- Lifecycle with Podman and curl stubbed (Git for real) -----------------

lifecycle_setup() {
  export SPILLWAY_ALLOW_ROOT=1
  export HOME="$BATS_TEST_TMPDIR/home"; mkdir -p "$HOME"
  export STATE_DIR="$HOME/state" ROUTES_DIR="$HOME/routes"
  export LIMITS_FILE="$BATS_TEST_TMPDIR/limits" SPILLWAY_ENV_WAIT=5
  export LAYOUT_VERSION_FILE="$BATS_TEST_TMPDIR/layout-version" MIGRATE_LOCK_FILE="$BATS_TEST_TMPDIR/migrate.lock"
  printf '2\n' > "$LAYOUT_VERSION_FILE"
  export SPILLWAY_ROOT="$BATS_TEST_TMPDIR/root"; mkdir -p "$SPILLWAY_ROOT"
  mkdir -p "$BATS_TEST_TMPDIR/bin"
  printf '#!/bin/sh\nexit 0\n' > "$BATS_TEST_TMPDIR/bin/podman"
  printf '#!/bin/sh\nprintf 200\n' > "$BATS_TEST_TMPDIR/bin/curl"
  chmod +x "$BATS_TEST_TMPDIR/bin/"*
  export PATH="$BATS_TEST_TMPDIR/bin:$PATH"
  # "origin" with a remote-only branch, then the project clone at $SPILLWAY_ROOT/demo/repo
  git init -q -b main "$BATS_TEST_TMPDIR/origin"
  mkdir -p "$BATS_TEST_TMPDIR/origin/.spillway"
  printf '#!/bin/sh\necho "$1 $SPILLWAY_ENV_SLUG $SPILLWAY_ENV_URL" >> "$HOME/hook.log"\n' > "$BATS_TEST_TMPDIR/origin/.spillway/env.sh"
  chmod +x "$BATS_TEST_TMPDIR/origin/.spillway/env.sh"
  git -C "$BATS_TEST_TMPDIR/origin" add . && git -C "$BATS_TEST_TMPDIR/origin" -c user.name=t -c user.email=t@t commit -qm init
  git -C "$BATS_TEST_TMPDIR/origin" branch remote-only
  git clone -q "$BATS_TEST_TMPDIR/origin" "$SPILLWAY_ROOT/demo/repo"
  install -d "$SPILLWAY_ROOT/demo/worktrees" "$SPILLWAY_ROOT/demo/briefs"
  REPO="$SPILLWAY_ROOT/demo/repo"
  SE="$BATS_TEST_DIRNAME/../bin/spillway-env.sh"
}

@test "lifecycle: new branch -> worktree, route, state, hook called, URL printed" {
  lifecycle_setup
  run --separate-stderr bash "$SE" up "$REPO" feature/Dark_Mode
  [ "$status" -eq 0 ]
  [ "$output" = "https://feature-dark-mode.dev.example.com" ]
  [ "$(git -C "$SPILLWAY_ROOT/demo/worktrees/feature-dark-mode" branch --show-current)" = "feature/Dark_Mode" ]
  grep -q 'env-feature-dark-mode-web:80' "$ROUTES_DIR/env-feature-dark-mode.yml"
  grep -q '^up feature-dark-mode https://feature-dark-mode.dev.example.com$' "$HOME/hook.log"
}

@test "lifecycle: branch existing only on origin is tracked, not recreated" {
  lifecycle_setup
  bash "$SE" up "$REPO" remote-only 2>/dev/null
  [ "$(git -C "$REPO" rev-parse --abbrev-ref "remote-only@{upstream}")" = "origin/remote-only" ]
}

@test "lifecycle: down removes route, worktree and state, keeps the branch, repo and briefs" {
  lifecycle_setup
  bash "$SE" up "$REPO" fix-1 2>/dev/null
  run bash "$SE" down fix-1
  [ "$status" -eq 0 ]
  [ ! -e "$ROUTES_DIR/env-fix-1.yml" ]
  [ ! -d "$SPILLWAY_ROOT/demo/worktrees/fix-1" ]
  [ ! -e "$STATE_DIR/fix-1.env" ]
  [ -d "$SPILLWAY_ROOT/demo/repo" ]
  [ -d "$SPILLWAY_ROOT/demo/briefs" ]
  git -C "$REPO" show-ref -q --verify refs/heads/fix-1
  grep -q '^down fix-1 ' "$HOME/hook.log"
}

@test "lifecycle: MAX_ENVS from the limits file is enforced" {
  lifecycle_setup
  echo MAX_ENVS=1 > "$LIMITS_FILE"
  bash "$SE" up "$REPO" one 2>/dev/null
  run bash "$SE" up "$REPO" two
  [ "$status" -ne 0 ]
  [[ "$output" == *"limit reached: 1"* ]]
}

@test "lifecycle: up on an existing env is idempotent" {
  lifecycle_setup
  bash "$SE" up "$REPO" same 2>/dev/null
  run bash "$SE" up "$REPO" same
  [ "$status" -eq 0 ]
  [ "$(grep -c '^up same ' "$HOME/hook.log")" -eq 2 ]
}

@test "lifecycle: a project without hook is refused with a clear message" {
  lifecycle_setup
  git -C "$REPO" rm -q -r .spillway && git -C "$REPO" -c user.name=t -c user.email=t@t commit -qm nohook
  run bash "$SE" up "$REPO" nohook-branch --base main
  [ "$status" -ne 0 ]
  [[ "$output" == *".spillway/env.sh missing"* ]]
}

@test "lifecycle: ls --json is valid JSON" {
  lifecycle_setup
  bash "$SE" up "$REPO" a 2>/dev/null
  bash "$SE" up "$REPO" b 2>/dev/null
  bash "$SE" ls --json | python3 -c 'import json,sys; d=json.load(sys.stdin); assert {e["slug"] for e in d} == {"a","b"}'
}

@test "lifecycle: up calls claude-trust on the new worktree when it is installed" {
  lifecycle_setup
  printf '#!/bin/sh\necho "$@" >> "$HOME/trust.log"\n' > "$BATS_TEST_TMPDIR/bin/claude-trust"
  chmod +x "$BATS_TEST_TMPDIR/bin/claude-trust"
  bash "$SE" up demo trusted 2>/dev/null
  grep -qx "$SPILLWAY_ROOT/demo/worktrees/trusted" "$HOME/trust.log"
}

# --- Layout guard (see spillway-migrate) -----------------------------------

@test "compare_layout: equal, lower, higher, unknown" {
  [ "$(compare_layout 2 2)" = equal ]
  [ "$(compare_layout 1 2)" = lower ]
  [ "$(compare_layout 3 2)" = higher ]
  [ "$(compare_layout "" 2)" = unknown ]
  [ "$(compare_layout abc 2)" = unknown ]
}

@test "require_layout: 0 when equal, exit 3 with a message otherwise" {
  export LAYOUT_VERSION_FILE="$BATS_TEST_TMPDIR/lv" MIGRATE_LOCK_FILE="$BATS_TEST_TMPDIR/lock"
  printf '1\n' > "$LAYOUT_VERSION_FILE"
  run require_layout 1; [ "$status" -eq 0 ]
  run require_layout 2
  [ "$status" -eq 3 ]; [[ "$output" == *"spillway-migrate apply"* ]]
  printf '3\n' > "$LAYOUT_VERSION_FILE"
  run require_layout 2
  [ "$status" -eq 3 ]; [[ "$output" == *"spillway-update"* ]]
  rm -f "$LAYOUT_VERSION_FILE"
  run require_layout 2
  [ "$status" -eq 3 ]; [[ "$output" == *"unknown"* ]]
}

@test "require_layout: refuses while the migration lock is held" {
  export LAYOUT_VERSION_FILE="$BATS_TEST_TMPDIR/lv" MIGRATE_LOCK_FILE="$BATS_TEST_TMPDIR/lock"
  printf '1\n' > "$LAYOUT_VERSION_FILE"; : > "$MIGRATE_LOCK_FILE"
  flock "$MIGRATE_LOCK_FILE" -c 'sleep 10' & local holder=$!
  sleep 0.3
  run require_layout 1
  [ "$status" -eq 3 ]; [[ "$output" == *"migration in progress"* ]]
  kill "$holder" 2>/dev/null || true
}

@test "guard: a layout mismatch blocks up with exit 3, but ls still answers" {
  lifecycle_setup
  printf '9\n' > "$LAYOUT_VERSION_FILE"   # the tools expect v2
  run bash "$SE" up "$REPO" fix-x
  [ "$status" -eq 3 ]
  run --separate-stderr bash "$SE" ls
  [ "$status" -eq 0 ]
  [[ "$stderr" == *"WARNING"* ]]
}

@test "guard: stats is read-only and still runs during a layout mismatch" {
  lifecycle_setup
  printf '9\n' > "$LAYOUT_VERSION_FILE"   # the tools expect v2
  run --separate-stderr bash "$SE" stats no-such-env
  [ "$status" -ne 3 ]                      # not stopped by the guard
  [[ "$stderr" == *"WARNING"* ]]
  [[ "$stderr" == *"unknown environment"* ]]
}

# --- Projects root and project references (layout v2) ------------------------

@test "conf_get: key present, absent, junk values, commented lines" {
  f="$BATS_TEST_TMPDIR/conf"
  printf 'SPILLWAY_ROOT=/srv/spillway\nSPILLWAY_ROOT=junk value\n# SPILLWAY_ROOT=/nope\nMAX_ENVS=7\n' > "$f"
  [ "$(conf_get "$f" SPILLWAY_ROOT)" = "/srv/spillway" ]
  [ -z "$(conf_get "$f" MISSING)" ]
  [ "$(conf_get /nonexistent KEY)" = "" ]
}

@test "spillway_root: env, then conf file, then default; absolute without .. required" {
  export LIMITS_FILE="$BATS_TEST_TMPDIR/limits" HOME="$BATS_TEST_TMPDIR/home"; mkdir -p "$HOME"
  unset SPILLWAY_ROOT
  [ "$(spillway_root)" = "$HOME/spillway" ]
  printf 'SPILLWAY_ROOT=/srv/spillway\n' > "$LIMITS_FILE"
  [ "$(spillway_root)" = "/srv/spillway" ]
  [ "$(SPILLWAY_ROOT=/env/root; spillway_root)" = "/env/root" ]
  run bash -c "source '$BATS_TEST_DIRNAME/../bin/spillway-env.sh'; LIMITS_FILE='$LIMITS_FILE'; SPILLWAY_ROOT=relative/path; spillway_root"
  [ "$status" -ne 0 ]
  run bash -c "source '$BATS_TEST_DIRNAME/../bin/spillway-env.sh'; LIMITS_FILE='$LIMITS_FILE'; SPILLWAY_ROOT=/a/../b; spillway_root"
  [ "$status" -ne 0 ]
}

@test "project_dir and resolve_project: root level, group, unique and ambiguous bare names" {
  lifecycle_setup
  mkdir -p "$SPILLWAY_ROOT/grp"; touch "$SPILLWAY_ROOT/grp/.spillway-group"
  git clone -q "$BATS_TEST_TMPDIR/origin" "$SPILLWAY_ROOT/grp/demo/repo"
  [ "$(project_dir "$SPILLWAY_ROOT" "" demo)" = "$SPILLWAY_ROOT/demo" ]
  [ "$(project_dir "$SPILLWAY_ROOT" grp demo)" = "$SPILLWAY_ROOT/grp/demo" ]
  [ "$(resolve_project "$SPILLWAY_ROOT" grp/demo)" = "$SPILLWAY_ROOT/grp/demo" ]
  # bare "demo" is ambiguous (root + grp)
  run resolve_project "$SPILLWAY_ROOT" demo
  [ "$status" -ne 0 ]
  [[ "$output" == *"grp/demo"* ]]
  # unique bare name resolves
  git clone -q "$BATS_TEST_TMPDIR/origin" "$SPILLWAY_ROOT/other/repo" 2>/dev/null
  [ "$(resolve_project "$SPILLWAY_ROOT" other)" = "$SPILLWAY_ROOT/other" ]
}

@test "project_of_repo: root project, grouped project, outside refused" {
  lifecycle_setup
  [ "$(project_of_repo "$SPILLWAY_ROOT" "$SPILLWAY_ROOT/demo/repo")" = "$SPILLWAY_ROOT/demo" ]
  mkdir -p "$SPILLWAY_ROOT/grp"; touch "$SPILLWAY_ROOT/grp/.spillway-group"
  git clone -q "$BATS_TEST_TMPDIR/origin" "$SPILLWAY_ROOT/grp/demo/repo" 2>/dev/null
  [ "$(project_of_repo "$SPILLWAY_ROOT" "$SPILLWAY_ROOT/grp/demo/repo")" = "$SPILLWAY_ROOT/grp/demo" ]
  run project_of_repo "$SPILLWAY_ROOT" "$BATS_TEST_TMPDIR/origin"
  [ "$status" -ne 0 ]
}

@test "lifecycle: up by project name and by group/project" {
  lifecycle_setup
  mkdir -p "$SPILLWAY_ROOT/grp"; touch "$SPILLWAY_ROOT/grp/.spillway-group"
  git clone -q "$BATS_TEST_TMPDIR/origin" "$SPILLWAY_ROOT/grp/other/repo"
  run bash "$SE" up demo feature-x
  [ "$status" -eq 0 ]
  [ -d "$SPILLWAY_ROOT/demo/worktrees/feature-x" ]
  run bash "$SE" up grp/other feature-y
  [ "$status" -eq 0 ]
  [ -d "$SPILLWAY_ROOT/grp/other/worktrees/feature-y" ]
}

@test "lifecycle: ambiguous bare project name is refused" {
  lifecycle_setup
  mkdir -p "$SPILLWAY_ROOT/grp"; touch "$SPILLWAY_ROOT/grp/.spillway-group"
  git clone -q "$BATS_TEST_TMPDIR/origin" "$SPILLWAY_ROOT/grp/demo/repo"
  run bash "$SE" up demo fix-1
  [ "$status" -ne 0 ]
  [[ "$output" == *"ambiguous"* ]]
}

@test "lifecycle: up on a repo outside the layout is refused" {
  lifecycle_setup
  run bash "$SE" up "$BATS_TEST_TMPDIR/origin" fix-1
  [ "$status" -ne 0 ]
  [[ "$output" == *"not a Spillway project"* ]]
}

@test "guard: help (no argument, -h, --help) exits 0 even when the layout needs migrating" {
  lifecycle_setup
  printf '1\n' > "$LAYOUT_VERSION_FILE"   # the tools expect v2
  local a
  for a in "" -h --help; do
    if [ -z "$a" ]; then run --separate-stderr bash "$SE"; else run --separate-stderr bash "$SE" "$a"; fi
    [ "$status" -eq 0 ]
    [[ "$output" == *"spillway-env up"* ]]
    [[ "$stderr" != *"layout"* ]]
  done
}

@test "guard: help exits 0 while a migration holds the lock" {
  lifecycle_setup
  : > "$MIGRATE_LOCK_FILE"
  flock "$MIGRATE_LOCK_FILE" -c 'sleep 10' & local holder=$!
  sleep 0.3
  run bash "$SE" --help
  kill "$holder" 2>/dev/null || true
  [ "$status" -eq 0 ]
  [[ "$output" == *"spillway-env up"* ]]
}

@test "the default migration lock is in /run/spillway (root-owned), not /run/lock" {
  [ "$(env -u MIGRATE_LOCK_FILE bash -c 'DEV_DOMAIN=x; source "$1"; printf "%s" "$MIGRATE_LOCK_FILE"' _ "$BATS_TEST_DIRNAME/../bin/spillway-env.sh")" = /run/spillway/spillway-migrate.lock ]
}
