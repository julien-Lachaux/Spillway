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
  export STATE_DIR="$HOME/state" ROUTES_DIR="$HOME/routes" WORKTREES_DIR="$HOME/worktrees"
  export LIMITS_FILE="$BATS_TEST_TMPDIR/limits" SPILLWAY_ENV_WAIT=5
  export LAYOUT_VERSION_FILE="$BATS_TEST_TMPDIR/layout-version" MIGRATE_LOCK_FILE="$BATS_TEST_TMPDIR/migrate.lock"
  printf '1\n' > "$LAYOUT_VERSION_FILE"
  mkdir -p "$BATS_TEST_TMPDIR/bin"
  printf '#!/bin/sh\nexit 0\n' > "$BATS_TEST_TMPDIR/bin/podman"
  printf '#!/bin/sh\nprintf 200\n' > "$BATS_TEST_TMPDIR/bin/curl"
  chmod +x "$BATS_TEST_TMPDIR/bin/"*
  export PATH="$BATS_TEST_TMPDIR/bin:$PATH"
  # "origin" with a remote-only branch, then a clone as the working repo
  git init -q -b main "$BATS_TEST_TMPDIR/origin"
  mkdir -p "$BATS_TEST_TMPDIR/origin/.spillway"
  printf '#!/bin/sh\necho "$1 $SPILLWAY_ENV_SLUG $SPILLWAY_ENV_URL" >> "$HOME/hook.log"\n' > "$BATS_TEST_TMPDIR/origin/.spillway/env.sh"
  chmod +x "$BATS_TEST_TMPDIR/origin/.spillway/env.sh"
  git -C "$BATS_TEST_TMPDIR/origin" add . && git -C "$BATS_TEST_TMPDIR/origin" -c user.name=t -c user.email=t@t commit -qm init
  git -C "$BATS_TEST_TMPDIR/origin" branch remote-only
  git clone -q "$BATS_TEST_TMPDIR/origin" "$BATS_TEST_TMPDIR/repo"
  REPO="$BATS_TEST_TMPDIR/repo"
  SE="$BATS_TEST_DIRNAME/../bin/spillway-env.sh"
}

@test "lifecycle: new branch -> worktree, route, state, hook called, URL printed" {
  lifecycle_setup
  run --separate-stderr bash "$SE" up "$REPO" feature/Dark_Mode
  [ "$status" -eq 0 ]
  [ "$output" = "https://feature-dark-mode.dev.example.com" ]
  [ "$(git -C "$WORKTREES_DIR/repo/feature-dark-mode" branch --show-current)" = "feature/Dark_Mode" ]
  grep -q 'env-feature-dark-mode-web:80' "$ROUTES_DIR/env-feature-dark-mode.yml"
  grep -q '^up feature-dark-mode https://feature-dark-mode.dev.example.com$' "$HOME/hook.log"
}

@test "lifecycle: branch existing only on origin is tracked, not recreated" {
  lifecycle_setup
  bash "$SE" up "$REPO" remote-only 2>/dev/null
  [ "$(git -C "$REPO" rev-parse --abbrev-ref "remote-only@{upstream}")" = "origin/remote-only" ]
}

@test "lifecycle: down removes route, worktree and state, keeps the branch" {
  lifecycle_setup
  bash "$SE" up "$REPO" fix-1 2>/dev/null
  run bash "$SE" down fix-1
  [ "$status" -eq 0 ]
  [ ! -e "$ROUTES_DIR/env-fix-1.yml" ]
  [ ! -d "$WORKTREES_DIR/repo/fix-1" ]
  [ ! -e "$STATE_DIR/fix-1.env" ]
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
  printf '2\n' > "$LAYOUT_VERSION_FILE"   # the tools expect v1
  run bash "$SE" up "$REPO" fix-x
  [ "$status" -eq 3 ]
  run --separate-stderr bash "$SE" ls
  [ "$status" -eq 0 ]
  [[ "$stderr" == *"WARNING"* ]]
}
