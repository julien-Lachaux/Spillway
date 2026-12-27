#!/usr/bin/env bats
# Tests for the helpers of vps/podman-setup.sh, sourced. runuser is stubbed.

setup() {
  mkdir -p "$BATS_TEST_TMPDIR/stub" "$BATS_TEST_TMPDIR/agent-home"
  printf '#!/bin/sh\nshift 3 # -u <user> --\nexec "$@"\n' > "$BATS_TEST_TMPDIR/stub/runuser"
  chmod +x "$BATS_TEST_TMPDIR/stub/runuser"
  # Sourcing must stop before anything runs: fail here rather than go on if it does not.
  grep -q 'BASH_SOURCE\[0\]}" != "\$0"' "$BATS_TEST_DIRNAME/../vps/podman-setup.sh"
  # shellcheck source=../vps/podman-setup.sh
  source "$BATS_TEST_DIRNAME/../vps/podman-setup.sh"
  PATH="$BATS_TEST_TMPDIR/stub:$PATH"
  export AGENT_USER=agent AGENT_UID=1234 AGENT_HOME="$BATS_TEST_TMPDIR/agent-home"
}

@test "as_agent: a clean environment, no input, no control characters" {
  export OPERATOR_ONLY=value
  run as_agent /bin/sh -c 'env; if read -r x; then echo "read: $x"; fi; printf "raw: a\033[2Jb\n"' <<< typed
  [ "$status" -eq 0 ]
  [[ "$output" != *OPERATOR_ONLY* && "$output" != *"read: "* ]]
  [[ "$output" == *"XDG_RUNTIME_DIR=/run/user/1234"* && "$output" == *"HOME=$AGENT_HOME"* ]]
  [[ "$output" == *"raw: a[2Jb"* ]]
}

@test "as_agent: its own session, and the command's status" {
  run as_agent /bin/sh -c 'ps -o sid= -p $$'
  [ "$status" -eq 0 ]
  [ "$(echo $output)" != "$(echo $(ps -o sid= -p $$))" ]
  run as_agent /bin/sh -c 'exit 7'
  [ "$status" -eq 7 ]
}

@test "podman_accounts: the agent user for dev, the runner account for runner" {
  local conf="$BATS_TEST_TMPDIR/conf" roles expected
  [ "$(podman_accounts "$conf")" = agent ]   # no file yet
  while read -r roles expected; do
    printf 'SPILLWAY_ROLES=%s\nSPILLWAY_RUNNER_USER=runs\n' "$roles" > "$conf"
    [ "$(podman_accounts "$conf" | tr '\n' ' ')" = "${expected:+$expected }" ]
  done <<< $'dev agent\nrunner runs\ndev,runner agent runs\norchestrator'
  # By hand, with a space.
  printf 'SPILLWAY_ROLES=orchestrator, dev , runner\nSPILLWAY_RUNNER_USER=runs\n' > "$conf"
  [ "$(podman_accounts "$conf" | tr '\n' ' ')" = "agent runs " ]
  echo SPILLWAY_ROLES=runner > "$conf"
  run podman_accounts "$conf"; [ "$status" -ne 0 ]; [[ "$output" == *bootstrap.sh* ]]
}
