#!/usr/bin/env bats
# Tests for client/spillway-agent-run.sh: pure helpers (unit) and the launch itself
# (end-to-end with a fake token, a fake agent command and a throwaway HOME).
# No network, no real token, no real HOME.

bats_require_minimum_version 1.5.0

RUN="$BATS_TEST_DIRNAME/../client/spillway-agent-run.sh"
FAKE_TOKEN="github_pat_FAKE0000000000000000000000_notarealtoken"

setup() {
  # shellcheck source=../client/spillway-agent-run.sh
  source "$RUN"
  T="$BATS_TEST_TMPDIR"
  export HOME="$T/home"
  mkdir -p "$HOME/.config/agents-github"
  chmod 700 "$HOME/.config/agents-github"
  TOKEN_FILE="$HOME/.config/agents-github/readonly.token"
  unset SPILLWAY_AGENT_TOKEN_FILE
  # Fake agent: records that it ran and what it got from the environment.
  FAKE_AGENT="$T/fake-agent"
  MARKER="$T/agent-ran"
  cat >"$FAKE_AGENT" <<EOF
#!/usr/bin/env bash
{
  echo "ran"
  echo "GH_TOKEN=\${GH_TOKEN-<unset>}"
  echo "SSH_AUTH_SOCK=\${SSH_AUTH_SOCK-<unset>}"
  echo "GITHUB_TOKEN=\${GITHUB_TOKEN-<unset>}"
  echo "ARGS=\$*"
} >"$MARKER"
EOF
  chmod +x "$FAKE_AGENT"
  # Whatever the tool does, a test never opens a credential window on the operator's screen.
  unset DISPLAY WAYLAND_DISPLAY GIT_ASKPASS SSH_ASKPASS SSH_ASKPASS_REQUIRE
  export GIT_CONFIG_NOSYSTEM=1
  export SSH_AUTH_SOCK="$T/ssh-agent.sock" GITHUB_TOKEN="operator-token-must-not-leak"
}

write_token() { printf '%s' "$1" >"$TOKEN_FILE"; chmod 600 "$TOKEN_FILE"; }

# --- unit ------------------------------------------------------------------

@test "trim: strips surrounding whitespace and newlines" {
  run trim $'  abc\r\n\n'
  [ "$output" = "abc" ]
  run trim $'\n\t '
  [ "$output" = "" ]
}

@test "token_shape_ok: accepts fine-grained tokens only" {
  run token_shape_ok "$FAKE_TOKEN";                        [ "$status" -eq 0 ]
  run token_shape_ok "ghp_0123456789abcdefghijABCDEFGHIJ"; [ "$status" -ne 0 ]
  run token_shape_ok "gho_0123456789abcdefghijABCDEFGHIJ"; [ "$status" -ne 0 ]
  run token_shape_ok "github_pat_short";                   [ "$status" -ne 0 ]
  run token_shape_ok "$FAKE_TOKEN extra";                  [ "$status" -ne 0 ]
  run token_shape_ok "";                                   [ "$status" -ne 0 ]
}

@test "mode_private: only owner access is accepted" {
  run mode_private 600; [ "$status" -eq 0 ]
  run mode_private 400; [ "$status" -eq 0 ]
  run mode_private 640; [ "$status" -ne 0 ]
  run mode_private 644; [ "$status" -ne 0 ]
  run mode_private 604; [ "$status" -ne 0 ]
}

@test "git_config_env: resets helpers and never embeds a token value" {
  GH_TOKEN="$FAKE_TOKEN" run git_config_env
  [ "$status" -eq 0 ]
  [[ "$output" != *"$FAKE_TOKEN"* ]]
  [[ "$output" == *'$GH_TOKEN'* ]]
}

# --- fail closed -------------------------------------------------------------

@test "file absent: exit != 0, clear message, command not run" {
  run --separate-stderr "$RUN" "$FAKE_AGENT"
  [ "$status" -eq 78 ]
  [[ "$stderr" == *"token file not found"* ]]
  [[ "$stderr" == *"agent not started"* ]]
  [ ! -e "$MARKER" ]
}

@test "file empty: exit != 0, command not run" {
  : >"$TOKEN_FILE"; chmod 600 "$TOKEN_FILE"
  run --separate-stderr "$RUN" "$FAKE_AGENT"
  [ "$status" -eq 78 ]
  [[ "$stderr" == *"token file is empty"* ]]
  [ ! -e "$MARKER" ]
}

@test "file with whitespace only: treated as empty" {
  printf ' \n\n' >"$TOKEN_FILE"; chmod 600 "$TOKEN_FILE"
  run "$RUN" "$FAKE_AGENT"
  [ "$status" -eq 78 ]; [ ! -e "$MARKER" ]
}

@test "file unreadable: exit != 0, command not run" {
  [ "$(id -u)" -ne 0 ] || skip "root reads any file"
  write_token "$FAKE_TOKEN"; chmod 000 "$TOKEN_FILE"
  run --separate-stderr "$RUN" "$FAKE_AGENT"
  [ "$status" -eq 78 ]; [[ "$stderr" == *"not readable"* ]]; [ ! -e "$MARKER" ]
}

@test "file readable by group or others: refused" {
  write_token "$FAKE_TOKEN"; chmod 644 "$TOKEN_FILE"
  run --separate-stderr "$RUN" "$FAKE_AGENT"
  [ "$status" -eq 78 ]; [[ "$stderr" == *"too open"* ]]; [ ! -e "$MARKER" ]
}

@test "symlink or directory instead of a file: refused" {
  write_token "$FAKE_TOKEN"
  ln -s "$TOKEN_FILE" "$T/link.token"
  SPILLWAY_AGENT_TOKEN_FILE="$T/link.token" run "$RUN" "$FAKE_AGENT"
  [ "$status" -eq 78 ]; [ ! -e "$MARKER" ]
  SPILLWAY_AGENT_TOKEN_FILE="$T" run "$RUN" "$FAKE_AGENT"
  [ "$status" -eq 78 ]; [ ! -e "$MARKER" ]
}

@test "classic token: refused" {
  write_token "ghp_0123456789abcdefghijABCDEFGHIJ"
  run --separate-stderr "$RUN" "$FAKE_AGENT"
  [ "$status" -eq 78 ]; [[ "$stderr" == *"fine-grained"* ]]; [ ! -e "$MARKER" ]
}

@test "token value never appears in error messages" {
  write_token "$FAKE_TOKEN"; chmod 644 "$TOKEN_FILE"
  run "$RUN" "$FAKE_AGENT"
  [[ "$output" != *"$FAKE_TOKEN"* ]]
}

@test "usage: no command, or an option/assignment as command, is refused" {
  write_token "$FAKE_TOKEN"
  run "$RUN";                [ "$status" -eq 64 ]
  run "$RUN" --;             [ "$status" -eq 64 ]
  run "$RUN" -i "$FAKE_AGENT"; [ "$status" -eq 64 ]
  run "$RUN" X=1 "$FAKE_AGENT"; [ "$status" -eq 64 ]
  [ ! -e "$MARKER" ]
}

# --- launch --------------------------------------------------------------------

@test "file present: GH_TOKEN exported, SSH_AUTH_SOCK and GITHUB_TOKEN unset" {
  write_token "$FAKE_TOKEN"$'\n'
  run "$RUN" "$FAKE_AGENT" --agent reviewer
  [ "$status" -eq 0 ]
  grep -qx "ran" "$MARKER"
  grep -qx "GH_TOKEN=$FAKE_TOKEN" "$MARKER"
  grep -qx "SSH_AUTH_SOCK=<unset>" "$MARKER"
  grep -qx "GITHUB_TOKEN=<unset>" "$MARKER"
  grep -qx "ARGS=--agent reviewer" "$MARKER"
}

@test "-- separator and configurable path" {
  printf '%s' "$FAKE_TOKEN" >"$T/other.token"; chmod 600 "$T/other.token"
  SPILLWAY_AGENT_TOKEN_FILE="$T/other.token" run "$RUN" -- "$FAKE_AGENT" x
  [ "$status" -eq 0 ]
  grep -qx "GH_TOKEN=$FAKE_TOKEN" "$MARKER"
}

@test "exit code of the agent is passed through" {
  write_token "$FAKE_TOKEN"
  run "$RUN" sh -c 'exit 7'
  [ "$status" -eq 7 ]
}

@test "token is not in the child's command line" {
  write_token "$FAKE_TOKEN"
  run "$RUN" sh -c 'tr "\0" " " </proc/$$/cmdline'
  [ "$status" -eq 0 ]
  [[ "$output" != *"$FAKE_TOKEN"* ]]
}

@test "git over HTTPS gets the read-only token, never the operator's stored credential" {
  command -v git >/dev/null || skip "git missing"
  # The operator's stored credential, as a credential.helper in the global config.
  printf 'https://operator:operator-secret@github.com\n' >"$HOME/.git-credentials"
  git config --global credential.helper store
  git config --global credential.https://github.com.helper store
  write_token "$FAKE_TOKEN"
  run "$RUN" sh -c 'printf "protocol=https\nhost=github.com\n\n" | GIT_TERMINAL_PROMPT=0 git credential fill'
  [ "$status" -eq 0 ]
  [[ "$output" == *"username=x-access-token"* ]]
  [[ "$output" == *"password=$FAKE_TOKEN"* ]]
  [[ "$output" != *"operator-secret"* ]]
}

@test "git to another host gets no credential at all" {
  command -v git >/dev/null || skip "git missing"
  printf 'https://operator:operator-secret@gitlab.com\n' >"$HOME/.git-credentials"
  git config --global credential.helper store
  write_token "$FAKE_TOKEN"
  run "$RUN" sh -c 'printf "protocol=https\nhost=gitlab.com\n\n" | GIT_TERMINAL_PROMPT=0 git credential fill'
  [ "$status" -ne 0 ]
  [[ "$output" != *"operator-secret"* ]]
}

@test "git and ssh never open a credential prompt: they fail instead" {
  command -v git >/dev/null || skip "git missing"
  # A prompt program that answers, as a window filled in by the operator would.
  printf '#!/bin/sh\necho asked >>"%s"\necho operator-secret\n' "$T/asked" >"$T/askpass"
  chmod +x "$T/askpass"
  write_token "$FAKE_TOKEN"
  local fill='printf "protocol=https\nhost=gitlab.com\n\n" | git credential fill'
  run env GIT_ASKPASS="$T/askpass" "$RUN" sh -c "$fill"
  [ "$status" -ne 0 ]; [ ! -e "$T/asked" ]
  run env SSH_ASKPASS="$T/askpass" SSH_ASKPASS_REQUIRE=force "$RUN" sh -c "$fill"
  [ "$status" -ne 0 ]; [ ! -e "$T/asked" ]
  git config --global core.askPass "$T/askpass"
  run "$RUN" sh -c "$fill"
  [ "$status" -ne 0 ]; [ ! -e "$T/asked" ]
  # ssh reads its own variables, for the passphrase of a key.
  run env SSH_ASKPASS="$T/askpass" SSH_ASKPASS_REQUIRE=force "$RUN" sh -c 'echo "${SSH_ASKPASS-unset} $SSH_ASKPASS_REQUIRE"'
  [ "$output" = "unset never" ]
}
