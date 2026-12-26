#!/usr/bin/env bats
# Tests for agent/runq-client-setup.sh: rendering helpers, then the whole script on a throwaway
# HOME (real ssh-keygen and `ssh -G`, no connection), and its call by `spillway-env setup`.

bats_require_minimum_version 1.5.0

setup() {
  export HOME="$BATS_TEST_TMPDIR/home"; mkdir -p "$HOME"
  export SPILLWAY_ALLOW_ROOT=1
  export SPILLWAY_RUNQ_RUNNER_HOST=runner-1.example.com SPILLWAY_RUNQ_RUNNER_USER=runner
  SETUP="$BATS_TEST_DIRNAME/../agent/runq-client-setup.sh"
  ssh-keygen -q -t ed25519 -N '' -C root@runner-1 -f "$BATS_TEST_TMPDIR/hostkey"
  SPILLWAY_RUNQ_RUNNER_HOSTKEY=$(cat "$BATS_TEST_TMPDIR/hostkey.pub"); export SPILLWAY_RUNQ_RUNNER_HOSTKEY
  PIN=$(cut -d' ' -f1,2 "$BATS_TEST_TMPDIR/hostkey.pub")
}

# Content, inode, mode and date of every file of the HOME.
state() { find "$HOME" -type f -printf '%p %i %m %T@\n' | sort; find "$HOME" -type f -exec sha256sum {} + | sort; }

# --- helpers ---------------------------------------------------------------

@test "ssh_alias: exact content" {
  source "$SETUP"
  run ssh_alias runner-1.example.com runner
  [ "$output" = "# Managed by runq-client-setup.sh - do not edit by hand.
Host runq-runner
    HostName runner-1.example.com
    User runner
    IdentityFile $HOME/.ssh/runq_ed25519
    IdentitiesOnly yes
    UserKnownHostsFile $HOME/.ssh/known_hosts
    StrictHostKeyChecking yes
    HostKeyAlgorithms ssh-ed25519" ]
}

@test "client_config: new file, then an existing one keeps its other settings" {
  source "$SETUP"
  run client_config "$HOME/none"
  [ "${lines[-1]}" = "SPILLWAY_RUNQ_HOST=runq-runner" ]
  printf 'SPILLWAY_RUNQ_HOST=old\nSPILLWAY_RUNQ_PROJECT=demo\nexport SPILLWAY_RUNQ_HOST=older\n' > "$HOME/conf"
  run client_config "$HOME/conf"
  [ "$output" = $'SPILLWAY_RUNQ_PROJECT=demo\nSPILLWAY_RUNQ_HOST=runq-runner' ]
}

@test "client_config: a former RUNQ_HOST line is replaced, not kept next to the new one" {
  source "$SETUP"
  printf 'RUNQ_HOST=old\nexport RUNQ_HOST=older\n' > "$HOME/conf"
  run client_config "$HOME/conf"
  [ "$output" = SPILLWAY_RUNQ_HOST=runq-runner ]
}

@test "host_key: drops the comment, refuses anything but one ed25519 key" {
  source "$SETUP"
  [ "$(host_key "$PIN some comment")" = "$PIN" ]
  run host_key "";                                 [ "$status" -ne 0 ]
  run host_key "ssh-rsa AAAAB3NzaC1yc2E=";          [ "$status" -ne 0 ]
  run host_key "SHA256:abcdef";                    [ "$status" -ne 0 ]
  run host_key "runner $PIN";                      [ "$status" -ne 0 ]
  run host_key "$PIN"$'\n'"$PIN";                  [ "$status" -ne 0 ]
}

@test "valid_host and valid_user: nothing that could add a line or an option" {
  source "$SETUP"
  local v
  for v in runner-1 runner.example.com 192.0.2.10 2001:db8::1; do valid_host "$v"; done
  for v in "" -oProxyCommand=x "a b" $'a\nb' 'a*' 'a,b'; do run valid_host "$v"; [ "$status" -ne 0 ]; done
  valid_user runner_1
  for v in "" -x "a b" $'a\nb' 'a@b'; do run valid_user "$v"; [ "$status" -ne 0 ]; done
}

# --- whole script ----------------------------------------------------------

@test "fresh HOME: key, pin, alias, client and config in place, only the public key on stdout" {
  run --separate-stderr bash "$SETUP"
  [ "$status" -eq 0 ]
  [ "$output" = "$(cat "$HOME/.ssh/runq_ed25519.pub")" ]
  [[ "$output" == "ssh-ed25519 "*" runq "* ]]
  [ "$(stat -c %a "$HOME/.ssh/runq_ed25519")" = 600 ]
  [ "$(stat -c %a "$HOME/.ssh")" = 700 ]
  ssh-keygen -y -P '' -f "$HOME/.ssh/runq_ed25519" >/dev/null   # no passphrase
  [ "$(cat "$HOME/.ssh/known_hosts")" = "runner-1.example.com $PIN" ]
  [ "$(cat "$HOME/.ssh/config")" = "Include $HOME/.ssh/config.d/*.conf" ]
  cmp "$HOME/.local/bin/runq-remote" "$BATS_TEST_DIRNAME/../runq/client/runq-remote"
  [ -x "$HOME/.local/bin/runq-remote" ]
  cmp "$HOME/.local/bin/spillway-settings" "$BATS_TEST_DIRNAME/../bin/spillway-settings.sh"
  grep -qx 'SPILLWAY_RUNQ_HOST=runq-runner' "$HOME/.config/runq/config"
  # A non-interactive shell finds the client.
  run env -i HOME="$HOME" PATH=/usr/bin:/bin bash -c '. ~/.bashrc; command -v runq-remote'
  [ "$output" = "$HOME/.local/bin/runq-remote" ]
}

@test "a second run changes no file at all" {
  bash "$SETUP" 2>/dev/null
  local before; before=$(state)
  run --separate-stderr bash "$SETUP"
  [ "$status" -eq 0 ]
  [ "$(state)" = "$before" ]
  [ "$output" = "$(cat "$HOME/.ssh/runq_ed25519.pub")" ]
}

@test "existing files: content kept, include first, bashrc line before the early return" {
  mkdir -p "$HOME/.ssh" "$HOME/.config/runq"
  printf 'Host other\n    User me' > "$HOME/.ssh/config"
  printf 'other.example.com ssh-ed25519 AAAA' > "$HOME/.ssh/known_hosts"   # no final newline
  printf 'SPILLWAY_RUNQ_PROJECT=demo\n' > "$HOME/.config/runq/config"
  printf 'case $- in *i*) ;; *) return ;; esac\nexport PATH="$HOME/.local/bin:$PATH"\n' > "$HOME/.bashrc"
  bash "$SETUP" 2>/dev/null
  [ "$(cat "$HOME/.ssh/config")" = "Include $HOME/.ssh/config.d/*.conf"$'\nHost other\n    User me' ]
  [ "$(cat "$HOME/.ssh/known_hosts")" = $'other.example.com ssh-ed25519 AAAA\nrunner-1.example.com '"$PIN" ]
  [ "$(cat "$HOME/.config/runq/config")" = $'SPILLWAY_RUNQ_PROJECT=demo\nSPILLWAY_RUNQ_HOST=runq-runner' ]
  [[ "$(head -n1 "$HOME/.bashrc")" == 'export PATH="$HOME/.local/bin:$PATH"'* ]]
  local before; before=$(state)
  bash "$SETUP" 2>/dev/null
  [ "$(state)" = "$before" ]
}

@test "an existing key is never regenerated; a lost .pub is rebuilt from it" {
  mkdir -p "$HOME/.ssh"
  ssh-keygen -q -t ed25519 -N '' -C mine -f "$HOME/.ssh/runq_ed25519"
  local sum pub; sum=$(sha256sum "$HOME/.ssh/runq_ed25519"); pub=$(cat "$HOME/.ssh/runq_ed25519.pub")
  rm "$HOME/.ssh/runq_ed25519.pub"
  run --separate-stderr bash "$SETUP"
  [ "$status" -eq 0 ]
  [ "$(sha256sum "$HOME/.ssh/runq_ed25519")" = "$sum" ]
  [ "$(cut -d' ' -f2 <<< "$output")" = "$(cut -d' ' -f2 <<< "$pub")" ]
}

@test "an existing key with a passphrase is refused, not replaced" {
  mkdir -p "$HOME/.ssh"
  ssh-keygen -q -t ed25519 -N secret -f "$HOME/.ssh/runq_ed25519"
  local sum; sum=$(sha256sum "$HOME/.ssh/runq_ed25519")
  run bash "$SETUP"
  [ "$status" -ne 0 ]; [[ "$output" == *"passphrase"* ]]
  [ "$(sha256sum "$HOME/.ssh/runq_ed25519")" = "$sum" ]
}

@test "missing or invalid parameters: refused before any change" {
  run env -u SPILLWAY_RUNQ_RUNNER_HOST bash "$SETUP"
  [ "$status" -ne 0 ]; [[ "$output" == *SPILLWAY_RUNQ_RUNNER_HOST* ]]
  run env -u SPILLWAY_RUNQ_RUNNER_USER bash "$SETUP"
  [ "$status" -ne 0 ]; [[ "$output" == *SPILLWAY_RUNQ_RUNNER_USER* ]]
  run env -u SPILLWAY_RUNQ_RUNNER_HOSTKEY bash "$SETUP"
  [ "$status" -ne 0 ]; [[ "$output" == *SPILLWAY_RUNQ_RUNNER_HOSTKEY* ]]
  [ -z "$(ls -A "$HOME")" ]
}

@test "another host key already pinned (hashed too): refused, known_hosts untouched" {
  mkdir -p "$HOME/.ssh"
  ssh-keygen -q -t ed25519 -N '' -f "$BATS_TEST_TMPDIR/other"
  echo "runner-1.example.com $(cut -d' ' -f1,2 "$BATS_TEST_TMPDIR/other.pub")" > "$HOME/.ssh/known_hosts"
  ssh-keygen -q -H -f "$HOME/.ssh/known_hosts" 2>/dev/null; rm -f "$HOME/.ssh/known_hosts.old"
  local before; before=$(state)
  run bash "$SETUP"
  [ "$status" -ne 0 ]; [[ "$output" == *"ssh-keygen -R runner-1.example.com"* ]]
  [ "$(state)" = "$before" ]
}

@test "a block of ~/.ssh/config that wins over the alias is reported" {
  mkdir -p "$HOME/.ssh"
  printf 'Host *\n    User someone\nInclude %s/.ssh/config.d/*.conf\n' "$HOME" > "$HOME/.ssh/config"
  run bash "$SETUP"
  [ "$status" -ne 0 ]; [[ "$output" == *"overrides the alias"* ]]
}

@test "never uses ssh-keyscan" {
  run ! grep -vE '^[[:space:]]*#' <(grep ssh-keyscan "$SETUP")
}

# --- spillway-env setup ----------------------------------------------------

env_setup() { # fake lib: each setup script logs its name
  export SPILLWAY_LIB="$BATS_TEST_TMPDIR/lib" SPILLWAY_LIMITS_FILE="$BATS_TEST_TMPDIR/limits" SPILLWAY_DEV_DOMAIN=dev.example.com
  export SPILLWAY_LAYOUT_VERSION_FILE="$BATS_TEST_TMPDIR/lv" SPILLWAY_MIGRATE_LOCK_FILE="$BATS_TEST_TMPDIR/lock"
  export SPILLWAY_DNS_RESOLVERS=ns1.example.com:53 SPILLWAY_GITHUB_EMAIL=a@example.com SPILLWAY_GITLAB_EMAIL=a@example.com CALLS="$BATS_TEST_TMPDIR/calls"
  echo 4 > "$SPILLWAY_LAYOUT_VERSION_FILE"; mkdir -p "$SPILLWAY_LIB/setup"
  local s
  for s in traefik-setup git-identity-setup runq-client-setup; do
    echo "echo $s >> \"\$CALLS\"" > "$SPILLWAY_LIB/setup/$s.sh"
  done
  SE="$BATS_TEST_DIRNAME/../bin/spillway-env.sh"
}

@test "spillway-env setup: links the runner when SPILLWAY_RUNQ_RUNNER_* are set" {
  env_setup
  run bash "$SE" setup
  [ "$status" -eq 0 ]
  [ "$(tr '\n' ' ' < "$CALLS")" = "traefik-setup git-identity-setup runq-client-setup " ]
}

@test "spillway-env setup: no runner, the rest still runs; a partial setting stops it first" {
  env_setup
  run env -u SPILLWAY_RUNQ_RUNNER_HOST bash "$SE" setup
  [ "$status" -ne 0 ]; [[ "$output" == *"set SPILLWAY_RUNQ_RUNNER_HOST"* ]]
  [ ! -e "$CALLS" ]
  run env -u SPILLWAY_RUNQ_RUNNER_HOST -u SPILLWAY_RUNQ_RUNNER_USER -u SPILLWAY_RUNQ_RUNNER_HOSTKEY bash "$SE" setup
  [ "$status" -eq 0 ]; [[ "$output" == *"run queue:"*"not set"* ]]
  [ "$(tr '\n' ' ' < "$CALLS")" = "traefik-setup git-identity-setup " ]
}
