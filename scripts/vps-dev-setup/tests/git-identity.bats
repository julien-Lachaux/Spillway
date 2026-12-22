#!/usr/bin/env bats
# Tests for spillway-git-identity.sh (unit) and git-identity-setup.sh (end-to-end
# against a throwaway HOME and repo: Git must refuse commits without the identity).

bats_require_minimum_version 1.5.0

setup() {
  export SPILLWAY_ALLOW_ROOT=1 SPILLWAY_OPERATOR="Jane Doe"
  # shellcheck source=../bin/spillway-git-identity.sh
  source "$BATS_TEST_DIRNAME/../bin/spillway-git-identity.sh"
  IDENTITY="$BATS_TEST_DIRNAME/../bin/spillway-git-identity.sh"
  SETUP="$BATS_TEST_DIRNAME/../agent/git-identity-setup.sh"
}

# --- unit ------------------------------------------------------------------

@test "model_label: accepts provider/model@version" {
  run model_label mistral/devstral-2@25.12
  [ "$status" -eq 0 ]; [ "$output" = "mistral/devstral-2@25.12" ]
  run model_label anthropic/claude-opus-5-5@20261101
  [ "$status" -eq 0 ]
  run model_label ollama/qwen3-coder:8b@q4_k_m
  [ "$status" -eq 0 ]
}

@test "model_label: --human" {
  run model_label --human
  [ "$output" = "human" ]
}

@test "model_label: rejects a model without version or provider" {
  run model_label mistral/devstral-2;  [ "$status" -ne 0 ]
  run model_label devstral-2@25.12;    [ "$status" -ne 0 ]
  run model_label "";                  [ "$status" -ne 0 ]
}

@test "model_label: rejects characters that could break the Git identity" {
  run model_label 'mistral/x@1<evil>';  [ "$status" -ne 0 ]
  run model_label $'mistral/x@1\nfoo';   [ "$status" -ne 0 ]
  run model_label 'mistral/x@1;rm -rf'; [ "$status" -ne 0 ]
}

@test "identity_name: operator, Spillway Agent and model all present" {
  run identity_name "Jane Doe" mistral/devstral-2@25.12
  [ "$output" = "Jane Doe via Spillway Agent (mistral/devstral-2@25.12)" ]
}

@test "main: prints eval-able exports" {
  run bash "$IDENTITY" mistral/devstral-2@25.12
  [ "$status" -eq 0 ]
  eval "$output"
  [ "$GIT_AUTHOR_NAME" = "Jane Doe via Spillway Agent (mistral/devstral-2@25.12)" ]
  [ "$GIT_COMMITTER_NAME" = "$GIT_AUTHOR_NAME" ]
  [ "$SPILLWAY_MODEL" = "mistral/devstral-2@25.12" ]
}

@test "main: invalid model exits non-zero and prints nothing on stdout" {
  run --separate-stderr bash "$IDENTITY" not-a-model
  [ "$status" -eq 2 ]; [ -z "$output" ]
}

@test "operator: from the settings file, the environment wins, an error with neither" {
  export SPILLWAY_LIMITS_FILE="$BATS_TEST_TMPDIR/conf"
  echo 'SPILLWAY_OPERATOR=John Smith' > "$SPILLWAY_LIMITS_FILE"
  [ "$(operator_name "$SPILLWAY_LIMITS_FILE")" = "Jane Doe" ]
  unset SPILLWAY_OPERATOR
  run bash "$IDENTITY" --human
  [ "$status" -eq 0 ]
  eval "$output"
  [ "$GIT_AUTHOR_NAME" = "John Smith via Spillway Agent (human)" ]
  echo 'SPILLWAY_OPERATOR="John Smith"' > "$SPILLWAY_LIMITS_FILE"   # quotes tolerated
  [ "$(operator_name "$SPILLWAY_LIMITS_FILE")" = "John Smith" ]
  rm "$SPILLWAY_LIMITS_FILE"
  run --separate-stderr bash "$IDENTITY" --human
  [ "$status" -ne 0 ]; [ -z "$output" ]; [[ "$stderr" == *"SPILLWAY_OPERATOR"* ]]
}

# --- end-to-end (throwaway HOME) --------------------------------------------

e2e_setup() {
  export HOME="$BATS_TEST_TMPDIR/home"; mkdir -p "$HOME"
  SPILLWAY_GITHUB_EMAIL=1+jane@users.noreply.github.com SPILLWAY_GITLAB_EMAIL=2-jane@users.noreply.gitlab.com bash "$SETUP" >/dev/null
  git init -q "$BATS_TEST_TMPDIR/repo"; cd "$BATS_TEST_TMPDIR/repo" || exit
  echo a > f; git add f
}

@test "e2e: commit refused without spillway-git-identity" {
  e2e_setup
  git remote add origin git@github-jane-site:jane-doe/site.git
  run git commit -qm test
  [ "$status" -ne 0 ]
}

@test "e2e: GitHub remote -> GitHub noreply e-mail and full identity" {
  e2e_setup
  git remote add origin git@github-jane-site:jane-doe/site.git
  eval "$(bash "$IDENTITY" mistral/devstral-2@25.12)"
  git commit -qm test
  [ "$(git log -1 --format='%an <%ae>')" = "Jane Doe via Spillway Agent (mistral/devstral-2@25.12) <1+jane@users.noreply.github.com>" ]
}

@test "e2e: GitLab remote with subgroups -> GitLab noreply e-mail" {
  e2e_setup
  git remote add origin git@gitlab-group-sub-project:group/sub/project.git
  eval "$(bash "$IDENTITY" --human)"
  git commit -qm test
  [ "$(git log -1 --format='%an <%ae>')" = "Jane Doe via Spillway Agent (human) <2-jane@users.noreply.gitlab.com>" ]
}

@test "e2e: repo without a known forge remote cannot commit" {
  e2e_setup
  eval "$(bash "$IDENTITY" --human)"
  run git commit -qm test
  [ "$status" -ne 0 ]
}

@test "e2e: setup is idempotent" {
  e2e_setup
  SPILLWAY_GITHUB_EMAIL=1+jane@users.noreply.github.com SPILLWAY_GITLAB_EMAIL=2-jane@users.noreply.gitlab.com bash "$SETUP" >/dev/null
  [ "$(git config --global --get-all 'includeIf.hasconfig:remote.*.url:git@github-*:*/**.path' | wc -l)" -eq 1 ]
}
