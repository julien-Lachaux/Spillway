#!/usr/bin/env bats
bats_require_minimum_version 1.5.0
# Unit tests for the pure helpers of spillway-env.sh (no Podman, no network).

setup() {
  export SPILLWAY_DEV_DOMAIN=dev.example.com
  # Never the settings of the machine that runs the tests.
  export SPILLWAY_LIMITS_FILE="$BATS_TEST_TMPDIR/limits"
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
  [[ "$output" == *'url: "http://ws-dark-mode-web:80"'* ]]
  [[ "$output" == *"ws-dark-mode:"* ]]
}

@test "route_yaml: output is valid YAML" {
  command -v python3 >/dev/null || skip "python3 missing"
  python3 -c 'import yaml' 2>/dev/null || skip "PyYAML missing"
  route_yaml s s.dev.example.fr | python3 -c 'import sys, yaml; yaml.safe_load(sys.stdin)'
}

@test "max_workspaces: default when the file is missing" {
  [ "$(max_workspaces /nonexistent)" = "4" ]
}

@test "max_workspaces: reads SPILLWAY_MAX_WORKSPACES, ignores junk" {
  f="$BATS_TEST_TMPDIR/limits"
  printf 'SPILLWAY_MAX_WORKSPACES=7\nSPILLWAY_MAX_WORKSPACES=abc\n# SPILLWAY_MAX_WORKSPACES=99\n' > "$f"
  [ "$(max_workspaces "$f")" = "7" ]
}

# --- Lifecycle with Podman and curl stubbed (Git for real) -----------------

lifecycle_setup() {
  export SPILLWAY_ALLOW_ROOT=1
  export HOME="$BATS_TEST_TMPDIR/home"; mkdir -p "$HOME"
  export SPILLWAY_STATE_DIR="$HOME/state" SPILLWAY_ROUTES_DIR="$HOME/routes"
  export SPILLWAY_LIMITS_FILE="$BATS_TEST_TMPDIR/limits" SPILLWAY_WORKSPACE_WAIT=5
  export SPILLWAY_LAYOUT_VERSION_FILE="$BATS_TEST_TMPDIR/layout-version" SPILLWAY_MIGRATE_LOCK_FILE="$BATS_TEST_TMPDIR/migrate.lock"
  printf '5\n' > "$SPILLWAY_LAYOUT_VERSION_FILE"
  export SPILLWAY_ROOT="$BATS_TEST_TMPDIR/root"; mkdir -p "$SPILLWAY_ROOT"
  mkdir -p "$BATS_TEST_TMPDIR/bin"
  printf '#!/bin/sh\nexit 0\n' > "$BATS_TEST_TMPDIR/bin/podman"
  printf '#!/bin/sh\nprintf 200\n' > "$BATS_TEST_TMPDIR/bin/curl"
  chmod +x "$BATS_TEST_TMPDIR/bin/"*
  export PATH="$BATS_TEST_TMPDIR/bin:$PATH"
  # "origin" with a remote-only branch, then the project clone at $SPILLWAY_ROOT/demo/repo
  git init -q -b main "$BATS_TEST_TMPDIR/origin"
  mkdir -p "$BATS_TEST_TMPDIR/origin/.spillway"
  printf '#!/bin/sh\necho "$1 $SPILLWAY_WORKSPACE_SLUG $SPILLWAY_WORKSPACE_URL" >> "$HOME/hook.log"\nenv | grep ^SPILLWAY_ > "$HOME/hook.env"\n' > "$BATS_TEST_TMPDIR/origin/.spillway/workspace.sh"
  chmod +x "$BATS_TEST_TMPDIR/origin/.spillway/workspace.sh"
  git -C "$BATS_TEST_TMPDIR/origin" add . && git -C "$BATS_TEST_TMPDIR/origin" -c user.name=t -c user.email=t@t commit -qm init
  git -C "$BATS_TEST_TMPDIR/origin" branch remote-only
  git clone -q "$BATS_TEST_TMPDIR/origin" "$SPILLWAY_ROOT/demo/repo"
  install -d "$SPILLWAY_ROOT/demo/worktrees" "$SPILLWAY_ROOT/demo/briefs"
  REPO="$SPILLWAY_ROOT/demo/repo"
  SE="$BATS_TEST_DIRNAME/../bin/spillway-env.sh"
}

@test "lifecycle: new branch -> worktree, route, state, hook called, URL printed" {
  lifecycle_setup
  run --separate-stderr bash "$SE" workspace up "$REPO" feature/Dark_Mode
  [ "$status" -eq 0 ]
  [ "$output" = "https://feature-dark-mode.dev.example.com" ]
  [ "$(git -C "$SPILLWAY_ROOT/demo/worktrees/feature-dark-mode" branch --show-current)" = "feature/Dark_Mode" ]
  grep -q 'ws-feature-dark-mode-web:80' "$SPILLWAY_ROUTES_DIR/ws-feature-dark-mode.yml"
  grep -q '^up feature-dark-mode https://feature-dark-mode.dev.example.com$' "$HOME/hook.log"
}

@test "lifecycle: branch existing only on origin is tracked, not recreated" {
  lifecycle_setup
  bash "$SE" workspace up "$REPO" remote-only 2>/dev/null
  [ "$(git -C "$REPO" rev-parse --abbrev-ref "remote-only@{upstream}")" = "origin/remote-only" ]
}

@test "lifecycle: down removes route, worktree and state, keeps the branch, repo and briefs" {
  lifecycle_setup
  bash "$SE" workspace up "$REPO" fix-1 2>/dev/null
  run bash "$SE" workspace down fix-1
  [ "$status" -eq 0 ]
  [ ! -e "$SPILLWAY_ROUTES_DIR/ws-fix-1.yml" ]
  [ ! -d "$SPILLWAY_ROOT/demo/worktrees/fix-1" ]
  [ ! -e "$SPILLWAY_STATE_DIR/fix-1.workspace" ]
  [ -d "$SPILLWAY_ROOT/demo/repo" ]
  [ -d "$SPILLWAY_ROOT/demo/briefs" ]
  git -C "$REPO" show-ref -q --verify refs/heads/fix-1
  grep -q '^down fix-1 ' "$HOME/hook.log"
}

@test "lifecycle: SPILLWAY_MAX_WORKSPACES from the limits file is enforced" {
  lifecycle_setup
  echo SPILLWAY_MAX_WORKSPACES=1 > "$SPILLWAY_LIMITS_FILE"
  bash "$SE" workspace up "$REPO" one 2>/dev/null
  run bash "$SE" workspace up "$REPO" two
  [ "$status" -ne 0 ]
  [[ "$output" == *"limit reached: 1"* ]]
}

@test "lifecycle: up on an existing workspace is idempotent" {
  lifecycle_setup
  bash "$SE" workspace up "$REPO" same 2>/dev/null
  run bash "$SE" workspace up "$REPO" same
  [ "$status" -eq 0 ]
  [ "$(grep -c '^up same ' "$HOME/hook.log")" -eq 2 ]
}

@test "lifecycle: a project without hook is refused with a clear message" {
  lifecycle_setup
  git -C "$REPO" rm -q -r .spillway && git -C "$REPO" -c user.name=t -c user.email=t@t commit -qm nohook
  run bash "$SE" workspace up "$REPO" nohook-branch --base main
  [ "$status" -ne 0 ]
  [[ "$output" == *".spillway/workspace.sh missing"* ]]
}

@test "lifecycle: ls --json is valid JSON" {
  lifecycle_setup
  bash "$SE" workspace up "$REPO" a 2>/dev/null
  bash "$SE" workspace up "$REPO" b 2>/dev/null
  bash "$SE" workspace ls --json | python3 -c 'import json,sys; d=json.load(sys.stdin); assert {e["slug"] for e in d} == {"a","b"}'
}

@test "lifecycle: ls --json escapes a branch name that holds quotes" {
  lifecycle_setup
  bash "$SE" workspace up demo 'a","x' 2>/dev/null
  bash "$SE" workspace ls --json | python3 -c 'import json,sys; d=json.load(sys.stdin); assert [e["branch"] for e in d] == ["a\",\"x"]'
}

@test "lifecycle: up calls claude-trust on the new worktree when it is installed" {
  lifecycle_setup
  printf '#!/bin/sh\necho "$@" >> "$HOME/trust.log"\n' > "$BATS_TEST_TMPDIR/bin/claude-trust"
  chmod +x "$BATS_TEST_TMPDIR/bin/claude-trust"
  bash "$SE" workspace up demo trusted 2>/dev/null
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
  export SPILLWAY_LAYOUT_VERSION_FILE="$BATS_TEST_TMPDIR/lv" SPILLWAY_MIGRATE_LOCK_FILE="$BATS_TEST_TMPDIR/lock"
  printf '1\n' > "$SPILLWAY_LAYOUT_VERSION_FILE"
  run require_layout 1; [ "$status" -eq 0 ]
  run require_layout 2
  [ "$status" -eq 3 ]; [[ "$output" == *"spillway-migrate apply"* ]]
  printf '5\n' > "$SPILLWAY_LAYOUT_VERSION_FILE"
  run require_layout 2
  [ "$status" -eq 3 ]; [[ "$output" == *"spillway-update"* ]]
  rm -f "$SPILLWAY_LAYOUT_VERSION_FILE"
  run require_layout 2
  [ "$status" -eq 3 ]; [[ "$output" == *"unknown"* ]]
}

@test "require_layout: refuses while the migration lock is held" {
  export SPILLWAY_LAYOUT_VERSION_FILE="$BATS_TEST_TMPDIR/lv" SPILLWAY_MIGRATE_LOCK_FILE="$BATS_TEST_TMPDIR/lock"
  printf '1\n' > "$SPILLWAY_LAYOUT_VERSION_FILE"; : > "$SPILLWAY_MIGRATE_LOCK_FILE"
  flock "$SPILLWAY_MIGRATE_LOCK_FILE" -c 'sleep 10' & local holder=$!
  sleep 0.3
  run require_layout 1
  [ "$status" -eq 3 ]; [[ "$output" == *"migration in progress"* ]]
  kill "$holder" 2>/dev/null || true
}

@test "guard: a layout mismatch blocks up with exit 3, but ls still answers" {
  lifecycle_setup
  printf '9\n' > "$SPILLWAY_LAYOUT_VERSION_FILE"   # the tools expect v4
  run bash "$SE" workspace up "$REPO" fix-x
  [ "$status" -eq 3 ]
  run --separate-stderr bash "$SE" workspace ls
  [ "$status" -eq 0 ]
  [[ "$stderr" == *"WARNING"* ]]
}

# --- Projects root and project references (layout v2) ------------------------

@test "conf_get: key present, absent, junk values, commented lines" {
  f="$BATS_TEST_TMPDIR/conf"
  printf 'SPILLWAY_ROOT=/srv/spillway\nSPILLWAY_ROOT=junk value\n# SPILLWAY_ROOT=/nope\nSPILLWAY_MAX_WORKSPACES=7\n' > "$f"
  [ "$(conf_get "$f" SPILLWAY_ROOT)" = "/srv/spillway" ]
  [ -z "$(conf_get "$f" MISSING)" ]
  [ "$(conf_get /nonexistent KEY)" = "" ]
}

@test "spillway_root: env, then conf file, then default; absolute without .. required" {
  export SPILLWAY_LIMITS_FILE="$BATS_TEST_TMPDIR/limits" HOME="$BATS_TEST_TMPDIR/home"; mkdir -p "$HOME"
  unset SPILLWAY_ROOT
  [ "$(spillway_root)" = "$HOME/spillway" ]
  printf 'SPILLWAY_ROOT=/srv/spillway\n' > "$SPILLWAY_LIMITS_FILE"
  [ "$(spillway_root)" = "/srv/spillway" ]
  [ "$(SPILLWAY_ROOT=/env/root; spillway_root)" = "/env/root" ]
  run bash -c "source '$BATS_TEST_DIRNAME/../bin/spillway-env.sh'; SPILLWAY_LIMITS_FILE='$SPILLWAY_LIMITS_FILE'; SPILLWAY_ROOT=relative/path; spillway_root"
  [ "$status" -ne 0 ]
  run bash -c "source '$BATS_TEST_DIRNAME/../bin/spillway-env.sh'; SPILLWAY_LIMITS_FILE='$SPILLWAY_LIMITS_FILE'; SPILLWAY_ROOT=/a/../b; spillway_root"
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
  run bash "$SE" workspace up demo feature-x
  [ "$status" -eq 0 ]
  [ -d "$SPILLWAY_ROOT/demo/worktrees/feature-x" ]
  run bash "$SE" workspace up grp/other feature-y
  [ "$status" -eq 0 ]
  [ -d "$SPILLWAY_ROOT/grp/other/worktrees/feature-y" ]
}

@test "lifecycle: ambiguous bare project name is refused" {
  lifecycle_setup
  mkdir -p "$SPILLWAY_ROOT/grp"; touch "$SPILLWAY_ROOT/grp/.spillway-group"
  git clone -q "$BATS_TEST_TMPDIR/origin" "$SPILLWAY_ROOT/grp/demo/repo"
  run bash "$SE" workspace up demo fix-1
  [ "$status" -ne 0 ]
  [[ "$output" == *"ambiguous"* ]]
}

@test "lifecycle: up on a repo outside the layout is refused" {
  lifecycle_setup
  run bash "$SE" workspace up "$BATS_TEST_TMPDIR/origin" fix-1
  [ "$status" -ne 0 ]
  [[ "$output" == *"not a Spillway project"* ]]
}

@test "guard: help (no argument, -h, --help) exits 0 even when the layout needs migrating" {
  lifecycle_setup
  printf '1\n' > "$SPILLWAY_LAYOUT_VERSION_FILE"   # the tools expect v4
  local a
  for a in "" -h --help; do
    if [ -z "$a" ]; then run --separate-stderr bash "$SE"; else run --separate-stderr bash "$SE" "$a"; fi
    [ "$status" -eq 0 ]
    [[ "$output" == *"spillway-env workspace up"* ]]
    [[ "$stderr" != *"layout"* ]]
  done
}

@test "guard: help exits 0 while a migration holds the lock" {
  lifecycle_setup
  : > "$SPILLWAY_MIGRATE_LOCK_FILE"
  flock "$SPILLWAY_MIGRATE_LOCK_FILE" -c 'sleep 10' & local holder=$!
  sleep 0.3
  run bash "$SE" --help
  kill "$holder" 2>/dev/null || true
  [ "$status" -eq 0 ]
  [[ "$output" == *"spillway-env workspace up"* ]]
}

@test "the default migration lock is in /run/spillway (root-owned), not /run/lock" {
  [ "$(env -u SPILLWAY_MIGRATE_LOCK_FILE bash -c 'SPILLWAY_DEV_DOMAIN=x; source "$1"; printf "%s" "$SPILLWAY_MIGRATE_LOCK_FILE"' _ "$BATS_TEST_DIRNAME/../bin/spillway-env.sh")" = /run/spillway/spillway-migrate.lock ]
}

# --- Environment commands: name, info, setup, workspace ----------------------

@test "guard: stats is read-only and still runs during a layout mismatch" {
  lifecycle_setup
  printf '9\n' > "$SPILLWAY_LAYOUT_VERSION_FILE"   # the tools expect v4
  run --separate-stderr bash "$SE" workspace stats no-such-workspace
  [ "$status" -eq 1 ]                      # not stopped by the guard
  [[ "$stderr" == *"WARNING"* ]]
  [[ "$stderr" == *"unknown workspace"* ]]
}

@test "dispatch: the old forms fail with exit 2 and name the new command, whatever the layout" {
  lifecycle_setup
  local v
  for v in up down ls stats; do
    run bash "$SE" "$v" demo x
    [ "$status" -eq 2 ]
    [[ "$output" == *"'spillway-env $v' is now 'spillway-env workspace $v'"* ]]
  done
  printf '1\n' > "$SPILLWAY_LAYOUT_VERSION_FILE"
  run bash "$SE" up demo x
  [ "$status" -eq 2 ]
  [ ! -e "$HOME/hook.log" ]
}

@test "dispatch: usage errors exit 2" {
  lifecycle_setup
  run bash "$SE" nonsense; [ "$status" -eq 2 ]
  run bash "$SE" workspace; [ "$status" -eq 2 ]
  run bash "$SE" workspace nonsense; [ "$status" -eq 2 ]
  run bash "$SE" workspace up demo; [ "$status" -eq 2 ]
  run bash "$SE" workspace down; [ "$status" -eq 2 ]
  run bash "$SE" workspace stats; [ "$status" -eq 2 ]
  run bash "$SE" info --yaml; [ "$status" -eq 2 ]
}

@test "name: prints SPILLWAY_ENV_NAME; not configured (exit 1) without it or with an invalid one" {
  lifecycle_setup
  run --separate-stderr bash "$SE" name
  [ "$status" -eq 1 ]; [ -z "$output" ]; [[ "$stderr" == *"not configured"* ]]
  echo 'SPILLWAY_ENV_NAME=Not_A_Label' > "$SPILLWAY_LIMITS_FILE"
  run bash "$SE" name
  [ "$status" -eq 1 ]
  echo 'SPILLWAY_ENV_NAME=dev-server-1' > "$SPILLWAY_LIMITS_FILE"
  run --separate-stderr bash "$SE" name
  [ "$status" -eq 0 ]; [ "$output" = dev-server-1 ]
}

@test "info: table and --json, configured" {
  lifecycle_setup
  unset SPILLWAY_DEV_DOMAIN
  printf 'SPILLWAY_ENV_NAME=dev-server-1\nSPILLWAY_DEV_DOMAIN=dev.example.org\nSPILLWAY_MAX_WORKSPACES=7\n' > "$SPILLWAY_LIMITS_FILE"
  bash "$SE" workspace up demo a 2>/dev/null
  run --separate-stderr bash "$SE" info
  [ "$status" -eq 0 ]
  [[ "$output" == *"dev-server-1"* && "$output" == *"dev.example.org"* ]]
  bash "$SE" info --json | python3 -c 'import json,sys
assert json.load(sys.stdin) == {"name":"dev-server-1","domain":"dev.example.org","limits":{"max_workspaces":7},"usage":{"workspaces":1},"layout_version":5}'
}

@test "info: nothing configured gives null, no state directory gives 0 workspaces" {
  lifecycle_setup
  unset SPILLWAY_DEV_DOMAIN; rm "$SPILLWAY_LAYOUT_VERSION_FILE"
  bash "$SE" info --json 2>/dev/null | python3 -c 'import json,sys
assert json.load(sys.stdin) == {"name":None,"domain":None,"limits":{"max_workspaces":4},"usage":{"workspaces":0},"layout_version":None}'
}

@test "json_string: quotes and backslashes are escaped" {
  [ "$(json_string 'a"b\c')" = '"a\"b\\c"' ]
  [ "$(json_string '')" = null ]
}

@test "SPILLWAY_DEV_DOMAIN: from the settings file, the environment wins, up fails with neither" {
  lifecycle_setup
  echo 'SPILLWAY_DEV_DOMAIN=dev.example.org' > "$SPILLWAY_LIMITS_FILE"
  run --separate-stderr bash "$SE" workspace up demo a
  [ "$output" = "https://a.dev.example.com" ]
  unset SPILLWAY_DEV_DOMAIN
  run --separate-stderr bash "$SE" workspace up demo b
  [ "$output" = "https://b.dev.example.org" ]
  : > "$SPILLWAY_LIMITS_FILE"
  run bash "$SE" workspace up demo c
  [ "$status" -eq 1 ]; [[ "$output" == *"SPILLWAY_DEV_DOMAIN"* ]]
  run bash "$SE" workspace ls   # needs no domain
  [ "$status" -eq 0 ]
}

@test "hook: receives SPILLWAY_WORKSPACE_* and SPILLWAY_ENV_NAME, empty when not configured" {
  lifecycle_setup
  bash "$SE" workspace up demo a 2>/dev/null
  grep -qx 'SPILLWAY_WORKSPACE_SLUG=a' "$HOME/hook.env"
  grep -qx 'SPILLWAY_WORKSPACE_NAME=ws-a' "$HOME/hook.env"
  grep -qx 'SPILLWAY_WORKSPACE_HOST=a.dev.example.com' "$HOME/hook.env"
  grep -qx 'SPILLWAY_WORKSPACE_URL=https://a.dev.example.com' "$HOME/hook.env"
  grep -qx 'SPILLWAY_EDGE_NETWORK=edge' "$HOME/hook.env"
  grep -qx 'SPILLWAY_ENV_NAME=' "$HOME/hook.env"
  echo 'SPILLWAY_ENV_NAME=dev-server-1' > "$SPILLWAY_LIMITS_FILE"
  bash "$SE" workspace up demo a 2>/dev/null
  grep -qx 'SPILLWAY_ENV_NAME=dev-server-1' "$HOME/hook.env"
}

@test "no fallback on the old hook name" {
  lifecycle_setup
  git -C "$REPO" mv .spillway/workspace.sh .spillway/env.sh
  git -C "$REPO" -c user.name=t -c user.email=t@t commit -qm old
  run bash "$SE" workspace up demo old --base main
  [ "$status" -ne 0 ]; [[ "$output" == *".spillway/workspace.sh missing"* ]]
}

@test "a 53-character slug keeps the web alias within a DNS label" {
  local slug alias
  slug=$(printf 'a%.0s' $(seq 53))
  alias=$(route_yaml "$slug" h.example.com | sed -n 's|.*http://\(.*\):80.*|\1|p')
  [ "$alias" = "ws-$slug-web" ]
  [ "${#alias}" -le 63 ]
}

# --- Unreadable settings file -------------------------------------------------

teardown() { [ ! -d "$BATS_TEST_TMPDIR/closed" ] || chmod 755 "$BATS_TEST_TMPDIR/closed"; }

@test "max_workspaces: an unreadable file gives the default and a warning on stderr only" {
  [ "$EUID" -ne 0 ] || skip "root reads everything"
  f="$BATS_TEST_TMPDIR/conf"; echo SPILLWAY_MAX_WORKSPACES=9 > "$f"; chmod 000 "$f"
  run --separate-stderr max_workspaces "$f"
  [ "$status" -eq 0 ]; [ "$output" = 4 ]
  [[ "$stderr" == *"WARNING"*"$f"* ]]
}

@test "max_workspaces: a directory that is not searchable gives the default and a warning" {
  [ "$EUID" -ne 0 ] || skip "root reads everything"
  mkdir "$BATS_TEST_TMPDIR/closed"; f="$BATS_TEST_TMPDIR/closed/conf"
  echo SPILLWAY_MAX_WORKSPACES=9 > "$f"; chmod 000 "$BATS_TEST_TMPDIR/closed"
  run --separate-stderr max_workspaces "$f"
  [ "$status" -eq 0 ]; [ "$output" = 4 ]
  [[ "$stderr" == *"WARNING"*"$f"* ]]
}

@test "max_workspaces: a genuinely missing file gives no warning" {
  run --separate-stderr max_workspaces "$BATS_TEST_TMPDIR/conf"
  [ "$output" = 4 ]; [ -z "$stderr" ]
  run --separate-stderr max_workspaces "$BATS_TEST_TMPDIR/no-dir/conf"
  [ "$output" = 4 ]; [ -z "$stderr" ]
}

# --- setup ----------------------------------------------------------------------

setup_scripts() { # fake setup scripts that log their name and SPILLWAY_DEV_DOMAIN
  export SPILLWAY_DNS_RESOLVERS="ns1.example.com:53 ns2.example.com:53"
  export SPILLWAY_LIB="$BATS_TEST_TMPDIR/lib" SPILLWAY_GITHUB_EMAIL=a@example.com SPILLWAY_GITLAB_EMAIL=b@example.com
  mkdir -p "$SPILLWAY_LIB/setup" "$SPILLWAY_LIB/verify"
  local n
  for n in setup/traefik-setup setup/git-identity-setup verify/verify-workspaces; do
    printf 'echo "%s $SPILLWAY_DEV_DOMAIN" >> "$HOME/setup.log"\n' "$n" > "$SPILLWAY_LIB/$n.sh"
  done
}

@test "setup: runs traefik-setup then git-identity-setup, with SPILLWAY_DEV_DOMAIN from the file" {
  lifecycle_setup; setup_scripts
  unset SPILLWAY_DEV_DOMAIN; echo 'SPILLWAY_DEV_DOMAIN=dev.example.org' > "$SPILLWAY_LIMITS_FILE"
  run bash "$SE" setup
  [ "$status" -eq 0 ]
  [ "$(cat "$HOME/setup.log")" = "setup/traefik-setup dev.example.org
setup/git-identity-setup dev.example.org" ]
}

@test "setup: stops at the first failing script, and before any when a value is missing" {
  lifecycle_setup; setup_scripts
  local v
  for v in SPILLWAY_DNS_RESOLVERS SPILLWAY_GITLAB_EMAIL; do
    run env -u "$v" bash "$SE" setup
    [ "$status" -eq 1 ]; [[ "$output" == *"set $v"* ]]; [ ! -e "$HOME/setup.log" ]
  done
  echo 'exit 7' > "$SPILLWAY_LIB/setup/traefik-setup.sh"
  run bash "$SE" setup
  [ "$status" -eq 1 ]; [[ "$output" == *"traefik-setup failed"* ]]; [ ! -e "$HOME/setup.log" ]
}

@test "setup --check: runs the on-machine check and returns its status" {
  lifecycle_setup; setup_scripts
  run bash "$SE" setup --check
  [ "$status" -eq 0 ]; [ "$(cat "$HOME/setup.log")" = "verify/verify-workspaces dev.example.com" ]
  echo 'exit 1' > "$SPILLWAY_LIB/verify/verify-workspaces.sh"
  run bash "$SE" setup --check
  [ "$status" -eq 1 ]
}

@test "setup: scripts not installed -> points to spillway-update" {
  lifecycle_setup
  export SPILLWAY_LIB="$BATS_TEST_TMPDIR/none"
  run bash "$SE" setup
  [ "$status" -eq 1 ]; [[ "$output" == *"spillway-update"* ]]
}

@test "audits_object: covers every name that begins like the workspace's, and its label" {
  run bash -c 'source "$1"
    audits_object demo ws-demo-web "" && audits_object demo ws-demo-2-web demo-2 &&
    audits_object demo custom demo && ! audits_object demo ws-demo2-web "" &&
    ! audits_object demo traefik ""' _ "$BATS_TEST_DIRNAME/../bin/spillway-env.sh"
  [ "$status" -eq 0 ]
}
