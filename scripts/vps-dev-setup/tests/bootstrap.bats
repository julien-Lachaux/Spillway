#!/usr/bin/env bats
# Tests for the settings file helpers of vps/bootstrap.sh, sourced as non-root on temporary
# paths. The rest of the script changes a real machine and is covered by verify-access.sh.

bats_require_minimum_version 1.5.0

setup() {
  export SPILLWAY_PUBKEY_FILE=/dev/null SPILLWAY_ENV_NAME=dev-server-1 SPILLWAY_DEV_DOMAIN=dev.example.com SPILLWAY_OPERATOR="Jane Doe"
  export SPILLWAY_TS_HOSTNAME=dev-server-1
  unset SPILLWAY_MAX_WORKSPACES SPILLWAY_OPERATOR_USER SPILLWAY_AGENT_USER
  B="$BATS_TEST_DIRNAME/../vps/bootstrap.sh"
  CONF="$BATS_TEST_TMPDIR/environment.conf"
  ORIG_PATH=$PATH
}

load_helpers() { source "$B"; PATH=$ORIG_PATH; }

@test "refuses to run without a setting that has no default, and names it" {
  local v
  for v in SPILLWAY_ENV_NAME SPILLWAY_DEV_DOMAIN SPILLWAY_OPERATOR SPILLWAY_TS_HOSTNAME; do
    run env -u "$v" bash -c 'source "$1"' _ "$B"
    [ "$status" -ne 0 ]
    [[ "$output" == *"set $v"* ]]
  done
}

@test "validate_settings: good values pass, bad ones are named" {
  load_helpers
  validate_settings
  SPILLWAY_ENV_NAME=Dev_1 run validate_settings;                 [ "$status" -ne 0 ]; [[ "$output" == *SPILLWAY_ENV_NAME* ]]
  SPILLWAY_DEV_DOMAIN='x y' run validate_settings;               [ "$status" -ne 0 ]; [[ "$output" == *SPILLWAY_DEV_DOMAIN* ]]
  SPILLWAY_OPERATOR=$'a\nSPILLWAY_MAX_WORKSPACES=99' run validate_settings; [ "$status" -ne 0 ]
  local n
  for n in 0 -1 abc 1.5; do
    SPILLWAY_MAX_WORKSPACES=$n run validate_settings;   [ "$status" -ne 0 ]; [[ "$output" == *positive* ]]
  done
}

@test "creates environment.conf with mode 644, every key, readable by the tools" {
  load_helpers
  umask 077
  run create_environment_conf "$CONF"
  [ "$status" -eq 0 ]
  [ "$(stat -c %a "$CONF")" = 644 ]
  [ "$(grep -v '^#' "$CONF")" = "SPILLWAY_ENV_NAME=dev-server-1
SPILLWAY_DEV_DOMAIN=dev.example.com
SPILLWAY_OPERATOR=Jane Doe
SPILLWAY_OPERATOR_USER=spillway-operator
SPILLWAY_MAX_WORKSPACES=4
SPILLWAY_WORKSPACE_CONTAINER_CPUS=1
SPILLWAY_WORKSPACE_CONTAINER_MEMORY=512m
SPILLWAY_WORKSPACE_CONTAINER_PIDS=256
SPILLWAY_MAX_WORKSPACES_CEILING=4
SPILLWAY_AUTO_UPDATE=patch
SPILLWAY_MAX_RUNS=1
SPILLWAY_MAX_RUNS_CEILING=4" ]
  [ "$(ls "$BATS_TEST_TMPDIR"/environment.conf* | wc -l)" -eq 1 ]
  [ "$(SPILLWAY_LIMITS_FILE="$CONF" SPILLWAY_LAYOUT_VERSION_FILE=/nonexistent bash "$BATS_TEST_DIRNAME/../bin/spillway-env.sh" name 2>/dev/null)" = dev-server-1 ]
}

@test "the ceiling is never below the chosen limit" {
  export SPILLWAY_MAX_WORKSPACES=9
  load_helpers
  [ "$(environment_conf | grep -c '^SPILLWAY_MAX_WORKSPACES\(_CEILING\)\?=9$')" -eq 2 ]
}

@test "a second run leaves an existing file byte-for-byte unchanged" {
  printf 'SPILLWAY_MAX_WORKSPACES=2\n# mine' > "$CONF"
  local before; before=$(sha256sum "$CONF")
  load_helpers
  run create_environment_conf "$CONF"
  [ "$status" -eq 0 ]; [[ "$output" == *"content kept"* ]]
  [ "$(sha256sum "$CONF")" = "$before" ]
}

@test "the default limit is the same in bootstrap.sh and spillway-env.sh" {
  load_helpers
  local d; d=$(sed -n 's/^DEFAULT_MAX_WORKSPACES=\([0-9]*\).*/\1/p' "$BATS_TEST_DIRNAME/../bin/spillway-env.sh")
  [ "$SPILLWAY_MAX_WORKSPACES" = "$d" ]
}

@test "executed as non-root, it stops at once" {
  [ "$EUID" -ne 0 ] || skip "would configure this machine"
  run bash "$B"
  [ "$status" -ne 0 ]; [[ "$output" == *"run as root"* ]]
}

# --- Operator account --------------------------------------------------------

@test "operator account name: not root, not the agent user, a valid name" {
  load_helpers
  local n
  for n in root spillway-agent 'a b' Op '-x'; do
    OPERATOR_USER=$n run validate_settings; [ "$status" -ne 0 ]; [[ "$output" == *SPILLWAY_OPERATOR_USER* ]]
  done
}

@test "keys: the two accounts never share one; the operator file gets the restrictions" {
  load_helpers
  printf '# c\nssh-ed25519 AAAAagent one\n' > "$BATS_TEST_TMPDIR/a.pub"
  printf 'ssh-ed25519 AAAAoperator two\n' > "$BATS_TEST_TMPDIR/o.pub"
  separate_keys "$BATS_TEST_TMPDIR/a.pub" "$BATS_TEST_TMPDIR/o.pub"
  printf 'no-pty ssh-ed25519 AAAAagent other-comment\n' >> "$BATS_TEST_TMPDIR/o.pub"
  run separate_keys "$BATS_TEST_TMPDIR/a.pub" "$BATS_TEST_TMPDIR/o.pub"; [ "$status" -ne 0 ]
  run authorized_keys "$BATS_TEST_TMPDIR/a.pub" no-port-forwarding
  [ "$output" = 'from="100.64.0.0/10,fd7a:115c:a1e0::/48",no-agent-forwarding,no-X11-forwarding,no-user-rc,no-port-forwarding ssh-ed25519 AAAAagent one' ]
}

@test "recorded operator: read from the file, and a new machine without the file is not a failure" {
  load_helpers
  local conf="$BATS_TEST_TMPDIR/environment.conf"
  run recorded_operator "$conf"
  [ "$status" -eq 0 ]; [ -z "$output" ]
  printf 'SPILLWAY_OPERATOR_USER=jane\n' > "$conf"
  run recorded_operator "$conf"
  [ "$status" -eq 0 ]; [ "$output" = jane ]
}

# The real sshd reads the drop-in (-T needs no root), so the effective settings are checked.
@test "sshd drop-in: both accounts, no root, forwarding off for the operator only" {
  [ -x /usr/sbin/sshd ] || skip "no sshd"
  load_helpers
  ssh-keygen -q -t ed25519 -N '' -f "$BATS_TEST_TMPDIR/host"
  sshd_dropin > "$BATS_TEST_TMPDIR/10.conf"
  printf 'HostKey %s\nInclude %s\nPrintMotd no\n' "$BATS_TEST_TMPDIR/host" "$BATS_TEST_TMPDIR/10.conf" > "$BATS_TEST_TMPDIR/sshd_config"
  effective() { /usr/sbin/sshd -T -f "$BATS_TEST_TMPDIR/sshd_config" -C "user=$1,host=c,addr=100.64.0.1" | tr "[:upper:]" "[:lower:]"; }
  local op agent
  op=$(effective spillway-operator); agent=$(effective spillway-agent)
  for c in "$op" "$agent"; do
    grep -qx 'permitrootlogin no' <<< "$c"; grep -qx 'authenticationmethods publickey' <<< "$c"
    grep -qx 'allowusers spillway-agent' <<< "$c"; grep -qx 'allowusers spillway-operator' <<< "$c"
  done
  grep -qx 'allowtcpforwarding no' <<< "$op"
  grep -qx 'allowtcpforwarding local' <<< "$agent"
}

# su_members <agent-groups>: set_su_members with stubbed account tools
su_members() {
  load_helpers
  SPILLWAY_POLKIT_DIR="$BATS_TEST_TMPDIR/polkit"
  eval "id() { echo '$1'; }"
  usermod() { echo "usermod $*"; }
  gpasswd() { echo "gpasswd $*" >&3; }
  set_su_members su-users 3>&1
}

@test "su: a new machine leaves it to the operator alone, who is also the only polkit admin" {
  run su_members 'spillway-agent'
  [ "$status" -eq 0 ]; [[ "$output" != *usermod* ]]
  grep -q 'return \["unix-user:spillway-operator"\];' "$BATS_TEST_TMPDIR/polkit/00-spillway-admin.rules"
  [ "$(stat -c %a "$BATS_TEST_TMPDIR/polkit/00-spillway-admin.rules")" = 644 ]
}

@test "su: a machine where the agent user still has it keeps it, the operator is only added" {
  run su_members 'spillway-agent su-users'
  [ "$status" -eq 0 ]
  [[ "$output" == *"usermod -aG su-users spillway-operator"*"spillway-migrate apply"* ]]
  [[ "$output" != *gpasswd* ]]
  [ ! -e "$BATS_TEST_TMPDIR/polkit" ]
}
