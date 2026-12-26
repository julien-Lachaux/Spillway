#!/usr/bin/env bats
# Unit tests for the pure helpers of repo-add.sh (no network, no SSH).

bats_require_minimum_version 1.5.0

setup() {
  # shellcheck source=../bin/repo-add.sh
  source "$BATS_TEST_DIRNAME/../bin/repo-add.sh"
}

@test "parse_url: GitHub HTTPS" {
  run parse_url https://github.com/jane/myWebsiteV3
  [ "$status" -eq 0 ]; [ "$output" = "github.com jane/myWebsiteV3" ]
}

@test "parse_url: GitHub HTTPS with .git and trailing slash" {
  run parse_url https://github.com/jane/site.git/
  [ "$status" -eq 0 ]; [ "$output" = "github.com jane/site" ]
}

@test "parse_url: GitHub SCP-style SSH" {
  run parse_url git@github.com:jane/site.git
  [ "$status" -eq 0 ]; [ "$output" = "github.com jane/site" ]
}

@test "parse_url: GitLab with subgroups" {
  run parse_url git@gitlab.com:group/sub/project.git
  [ "$status" -eq 0 ]; [ "$output" = "gitlab.com group/sub/project" ]
}

@test "parse_url: ssh:// form" {
  run parse_url ssh://git@gitlab.com/group/project.git
  [ "$status" -eq 0 ]; [ "$output" = "gitlab.com group/project" ]
}

@test "parse_url: underscores and mixed case (my_Website_V3)" {
  run parse_url git@github.com:jane-Doe/my_Website_V3.git
  [ "$status" -eq 0 ]; [ "$output" = "github.com jane-Doe/my_Website_V3" ]
  [ "$(repo_alias github.com jane-Doe/my_Website_V3)" = "github-jane-doe-my-website-v3" ]
}

@test "parse_url: rejects unknown host" {
  run parse_url https://bitbucket.org/a/b
  [ "$status" -ne 0 ]
}

@test "parse_url: rejects missing owner" {
  run parse_url https://github.com/onlyrepo
  [ "$status" -ne 0 ]
}

@test "parse_url: rejects subgroups on GitHub" {
  run parse_url https://github.com/a/b/c
  [ "$status" -ne 0 ]
}

@test "parse_url: rejects path traversal and shell characters" {
  run parse_url 'https://github.com/a/../../etc'
  [ "$status" -ne 0 ]
  run parse_url 'https://github.com/a/b;rm -rf ~'
  [ "$status" -ne 0 ]
}

@test "repo_alias: lowercase, separators collapsed" {
  run repo_alias github.com Jane-Doe/myWebsiteV3
  [ "$output" = "github-jane-doe-mywebsitev3" ]
}

@test "repo_alias: GitLab subgroups and dots" {
  run repo_alias gitlab.com Group/Sub.Team/my_project
  [ "$output" = "gitlab-group-sub-team-my-project" ]
}

@test "repo_alias: GitHub and GitLab repos with the same path do not collide" {
  [ "$(repo_alias github.com a/b)" != "$(repo_alias gitlab.com a/b)" ]
}

@test "deploy_key_url: GitHub and GitLab settings pages" {
  [ "$(deploy_key_url github.com a/b)" = "https://github.com/a/b/settings/keys/new" ]
  [ "$(deploy_key_url gitlab.com g/s/p)" = "https://gitlab.com/g/s/p/-/settings/repository#js-deploy-keys-settings" ]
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

@test "guard: a layout mismatch blocks repo-add with exit 3, but --list still answers" {
  export SPILLWAY_LAYOUT_VERSION_FILE="$BATS_TEST_TMPDIR/lv" SPILLWAY_MIGRATE_LOCK_FILE="$BATS_TEST_TMPDIR/lock"
  printf '9\n' > "$SPILLWAY_LAYOUT_VERSION_FILE"   # the tools expect v4
  run bash "$BATS_TEST_DIRNAME/../bin/repo-add.sh" git@github.com:a/b.git
  [ "$status" -eq 3 ]
  run --separate-stderr bash "$BATS_TEST_DIRNAME/../bin/repo-add.sh" --list
  [ "$status" -eq 0 ]
  [[ "$stderr" == *"WARNING"* ]]
}

# --- Projects root and per-project folders (layout v2) -------------------------

@test "project_name: last segment of the forge path, unchanged" {
  [ "$(project_name owner/my_site)" = "my_site" ]
  [ "$(project_name group/sub/my_site.git)" = "my_site" ]
  [ "$(project_name owner/repo/)" = "repo" ]
  [ "$(project_name owner/My_Site-2)" = "My_Site-2" ]
}

@test "project_dir: with and without a group" {
  [ "$(project_dir /r "" demo)" = "/r/demo" ]
  [ "$(project_dir /r grp demo)" = "/r/grp/demo" ]
}

@test "spillway_root: env, conf file, default; absolute without .. required" {
  export SPILLWAY_LIMITS_FILE="$BATS_TEST_TMPDIR/limits" HOME="$BATS_TEST_TMPDIR/home"; mkdir -p "$HOME"
  unset SPILLWAY_ROOT
  [ "$(spillway_root)" = "$HOME/spillway" ]
  printf 'SPILLWAY_ROOT=/srv/spillway\n' > "$SPILLWAY_LIMITS_FILE"
  [ "$(spillway_root)" = "/srv/spillway" ]
  run bash -c "source '$BATS_TEST_DIRNAME/../bin/repo-add.sh'; SPILLWAY_LIMITS_FILE='$SPILLWAY_LIMITS_FILE'; SPILLWAY_ROOT=/a/../b; spillway_root"
  [ "$status" -ne 0 ]
}

# repo-add main with a stub ssh (git ls-remote fails fast, no network) and a
# throwaway HOME/root: used to test the collision rules before any side effect.
repo_add_env() {
  export HOME="$BATS_TEST_TMPDIR/home"; mkdir -p "$HOME"
  export SPILLWAY_ROOT="$BATS_TEST_TMPDIR/root"; mkdir -p "$SPILLWAY_ROOT"
  export SPILLWAY_LAYOUT_VERSION_FILE="$BATS_TEST_TMPDIR/lv" SPILLWAY_MIGRATE_LOCK_FILE="$BATS_TEST_TMPDIR/lock"
  printf '5\n' > "$SPILLWAY_LAYOUT_VERSION_FILE"
  mkdir -p "$BATS_TEST_TMPDIR/bin"
  printf '#!/bin/sh\nexit 255\n' > "$BATS_TEST_TMPDIR/bin/ssh"
  chmod +x "$BATS_TEST_TMPDIR/bin/ssh"
  export PATH="$BATS_TEST_TMPDIR/bin:$PATH"
}

@test "repo-add: same project name at the same place with another origin is refused" {
  repo_add_env
  git init -q "$SPILLWAY_ROOT/demo/repo"
  git -C "$SPILLWAY_ROOT/demo/repo" remote add origin git@github-other:a/other.git
  run bash "$BATS_TEST_DIRNAME/../bin/repo-add.sh" git@github.com:a/demo.git
  [ "$status" -ne 0 ]
  [[ "$output" == *"different repo already lives"* ]]
}

@test "repo-add: same name in another group is allowed (passes the collision check)" {
  command -v ssh-keygen >/dev/null || skip "needs ssh-keygen (repo-add creates the deploy key)"
  repo_add_env
  git init -q "$SPILLWAY_ROOT/demo/repo"
  git -C "$SPILLWAY_ROOT/demo/repo" remote add origin git@github-a:demo/demo.git
  run bash "$BATS_TEST_DIRNAME/../bin/repo-add.sh" git@github.com:a/demo.git --group grp
  [ "$status" -ne 0 ]
  # refused later, at the deploy-key wait (stub ssh) — not at the collision check
  [[ "$output" != *"different repo already lives"* ]]
  [[ "$output" == *"deploy key"* ]]
}

@test "repo-add: a group name that is already a project at the root is refused" {
  repo_add_env
  git init -q "$SPILLWAY_ROOT/grp/repo"
  run bash "$BATS_TEST_DIRNAME/../bin/repo-add.sh" git@github.com:a/demo.git --group grp
  [ "$status" -ne 0 ]
  [[ "$output" == *"already a project at the root"* ]]
}
