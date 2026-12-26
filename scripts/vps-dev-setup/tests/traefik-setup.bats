#!/usr/bin/env bats
# Tests for the settings checks of agent/traefik-setup.sh, which come before anything is written.
# The rest needs a real Podman and is covered by verify-http.sh.

bats_require_minimum_version 1.5.0

setup() {
  T="$BATS_TEST_DIRNAME/../agent/traefik-setup.sh"
  export HOME="$BATS_TEST_TMPDIR/home"; mkdir -p "$HOME"
  export SPILLWAY_DEV_DOMAIN=dev.example.com SPILLWAY_DNS_RESOLVERS="ns1.example.com:53 ns2.example.com:53"
  # A podman that is not rootless: the script stops there once the settings are accepted.
  mkdir "$BATS_TEST_TMPDIR/stub"
  printf '#!/bin/sh\necho false\n' > "$BATS_TEST_TMPDIR/stub/podman"; chmod +x "$BATS_TEST_TMPDIR/stub/podman"
  export PATH="$BATS_TEST_TMPDIR/stub:$PATH"
}

@test "traefik-setup: stops without a setting that has no default, and names it" {
  local v
  for v in SPILLWAY_DEV_DOMAIN SPILLWAY_DNS_RESOLVERS; do
    run env -u "$v" bash "$T"
    [ "$status" -ne 0 ]; [[ "$output" == *"set $v"* ]]
  done
}

@test "traefik-setup: the DNS servers are <host>:<port>, nothing else reaches the YAML" {
  [ "$EUID" -ne 0 ] || skip "refuses root first"
  run bash "$T"
  [ "$status" -ne 0 ]; [[ "$output" == *"podman is not rootless"* ]]
  local bad
  for bad in ns1.example.com 'ns1.example.com:53 a"b:53'; do
    SPILLWAY_DNS_RESOLVERS="$bad" run bash "$T"
    [ "$status" -ne 0 ]; [[ "$output" == *"invalid SPILLWAY_DNS_RESOLVERS"* ]]
  done
  [ ! -e "$HOME/.config" ]
}
