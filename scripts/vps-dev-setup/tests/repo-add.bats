#!/usr/bin/env bats
# Unit tests for the pure helpers of repo-add.sh (no network, no SSH).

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
