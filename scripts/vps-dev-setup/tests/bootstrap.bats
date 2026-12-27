#!/usr/bin/env bats
# Tests for the settings file helpers of vps/bootstrap.sh, sourced as non-root on temporary
# paths. The rest of the script changes a real machine and is covered by verify-access.sh.

bats_require_minimum_version 1.5.0

setup() {
  export SPILLWAY_PUBKEY_FILE=/dev/null SPILLWAY_ENV_NAME=dev-server-1 SPILLWAY_DEV_DOMAIN=dev.example.com SPILLWAY_OPERATOR="Jane Doe"
  export SPILLWAY_TS_HOSTNAME=dev-server-1
  unset SPILLWAY_MAX_WORKSPACES SPILLWAY_OPERATOR_USER SPILLWAY_AGENT_USER SPILLWAY_RUNNER_USER \
    SPILLWAY_ROLES SPILLWAY_HTTPS_REDIRECT SPILLWAY_TS_TAG SPILLWAY_TS_TAG_{DEV,RUNNER,ORCHESTRATOR}
  B="$BATS_TEST_DIRNAME/../vps/bootstrap.sh"
  CONF="$BATS_TEST_TMPDIR/environment.conf"
  ORIG_PATH=$PATH
}

load_helpers() { source "$B"; PATH=$ORIG_PATH CONF="$BATS_TEST_TMPDIR/environment.conf"; }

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

# --- Roles -------------------------------------------------------------------

@test "roles: dev by default, each one once, sensei and unknown ones refused" {
  load_helpers
  [ "$ROLES" = dev ]
  local r
  for r in dev runner orchestrator dev,runner,orchestrator; do valid_roles "$r"; done
  for r in '' sensei dev,sensei dev,dev 'dev, runner' ,dev dev, dev,,runner x 'dev;id'; do
    run valid_roles "$r"; [ "$status" -ne 0 ] || { echo "accepted: $r"; return 1; }
  done
}

@test "roles: the file wins, a variable that says otherwise stops the script" {
  printf 'SPILLWAY_ROLES=runner,dev\n' > "$CONF"
  load_helpers
  settle_roles "$CONF"
  [ "$ROLES" = runner,dev ]
  SPILLWAY_ROLES=dev,runner settle_roles "$CONF"
  SPILLWAY_ROLES=dev run settle_roles "$CONF"
  [ "$status" -ne 0 ]; [[ "$output" == *"says runner,dev"* ]]
}

@test "roles: the account and the folder of a runner in place are not changed" {
  printf 'SPILLWAY_ROLES=runner\nSPILLWAY_RUNNER_USER=runs\n' > "$CONF"
  load_helpers
  settle_roles "$CONF"
  [ "$RUNNER_USER" = runs ]
  SPILLWAY_RUNNER_USER=other run settle_roles "$CONF"; [ "$status" -ne 0 ]
  echo SPILLWAY_RUNQ_HOME=/srv/runq >> "$CONF"
  run settle_roles "$CONF"; [ "$status" -ne 0 ]; [[ "$output" == */srv/runq* ]]
}

@test "roles: recorded in the settings, the rest of the file kept, a second run changes nothing" {
  printf 'SPILLWAY_ENV_NAME=runner-1\n# mine\nSPILLWAY_MAX_RUNS=2\n' > "$CONF"
  export SPILLWAY_ROLES=runner SPILLWAY_TS_TAG_RUNNER=tag:ci
  load_helpers
  settle_roles "$CONF"; role_settings "$CONF"
  [ "$(cat "$CONF")" = "SPILLWAY_ENV_NAME=runner-1
# mine
SPILLWAY_MAX_RUNS=2
SPILLWAY_ROLES=runner
SPILLWAY_HTTPS_REDIRECT=no
SPILLWAY_RUNNER_USER=spillway-runner
SPILLWAY_RUNQ_HOME=/var/lib/spillway/runq
SPILLWAY_TS_TAG_RUNNER=tag:ci" ]
  [ "$(stat -c %a "$CONF")" = 644 ]
  local before; before=$(stat -c '%i %Y' "$CONF")
  run role_settings "$CONF"; [ -z "$output" ]
  [ "$(stat -c '%i %Y' "$CONF")" = "$before" ]
}

@test "runner account name: not root, not one of the two others, a valid name" {
  load_helpers
  local n
  for n in root spillway-agent spillway-operator 'a b' -x; do
    RUNNER_USER=$n run validate_settings; [ "$status" -ne 0 ]; [[ "$output" == *SPILLWAY_RUNNER_USER* ]]
  done
}

@test "HTTPS: open for dev, closed for a runner, the recorded value kept, a variable wins" {
  load_helpers
  local roles expected
  while read -r roles expected; do
    printf 'SPILLWAY_ROLES=%s\n' "$roles" > "$CONF"
    HTTPS_REDIRECT=""; settle_roles "$CONF"
    [ "$HTTPS_REDIRECT" = "$expected" ]
  done <<< $'dev yes\nrunner no\norchestrator no\ndev,runner yes'
  printf 'SPILLWAY_ROLES=runner\nSPILLWAY_HTTPS_REDIRECT=yes\n' > "$CONF"
  HTTPS_REDIRECT=""; settle_roles "$CONF"; [ "$HTTPS_REDIRECT" = yes ]
  HTTPS_REDIRECT=no; settle_roles "$CONF"; [ "$HTTPS_REDIRECT" = no ]
  HTTPS_REDIRECT=maybe run validate_settings; [ "$status" -ne 0 ]
}

@test "roles: a list written by hand with spaces names the same roles, another mistake is refused" {
  load_helpers
  local written
  for written in 'runner, dev' ' runner ,dev' '"runner, dev"'; do
    printf 'SPILLWAY_ROLES=%s\n' "$written" > "$CONF"
    ROLES=dev; settle_roles "$CONF"
    has_role dev; has_role runner
  done
  for written in 'dev runner' dev,runer dev,; do
    printf 'SPILLWAY_ROLES=%s\n' "$written" > "$CONF"
    run settle_roles "$CONF"; [ "$status" -ne 0 ]; [[ "$output" == *"invalid SPILLWAY_ROLES"* ]]
  done
}

@test "firewall: with HTTPS as before, without it no web port and no redirection" {
  load_helpers
  HTTPS_REDIRECT=yes
  nftables_conf > "$BATS_TEST_TMPDIR/yes"
  grep -q 'iifname "tailscale0" tcp dport { 22, 443, 8443 } accept' "$BATS_TEST_TMPDIR/yes"
  [ "$(grep -c 'tcp dport 443 redirect to :8443' "$BATS_TEST_TMPDIR/yes")" -eq 2 ]
  HTTPS_REDIRECT=no SPILLWAY_ALLOW_PUBLIC_SSH=no
  nftables_conf > "$BATS_TEST_TMPDIR/no"
  grep -q 'iifname "tailscale0" tcp dport 22 accept' "$BATS_TEST_TMPDIR/no"
  run ! grep -E '443|redirect|chain (prerouting|output)|bootstrap only' "$BATS_TEST_TMPDIR/no"
  # Read by nft itself where a throwaway network namespace can be made.
  if unshare -rn nft list tables &>/dev/null; then
    unshare -rn nft -c -f "$BATS_TEST_TMPDIR/yes"; unshare -rn nft -c -f "$BATS_TEST_TMPDIR/no"
  fi
}

@test "tags: the base one and one per role, with the names of the settings" {
  load_helpers
  [ "$(ts_tags)" = tag:spillway-env,tag:spillway-dev ]
  ROLES=dev,runner,orchestrator
  [ "$(ts_tags)" = tag:spillway-env,tag:spillway-dev,tag:spillway-runner,tag:spillway-orchestrator ]
  printf 'SPILLWAY_ROLES=runner\nSPILLWAY_TS_TAG_RUNNER=tag:ci\n' > "$CONF"
  settle_roles "$CONF"
  [ "$(ts_tags)" = tag:spillway-env,tag:ci ]
  SPILLWAY_TS_TAG=tag:ci; [ "$(ts_tags)" = tag:ci ]
  local bad
  for bad in ci tag:CI 'tag:a b' tag: tag:a,x; do
    SPILLWAY_TS_TAG_RUNNER=$bad run ts_tags; [ "$status" -ne 0 ]
  done
}

@test "sshd drop-in: the runner account is let in with its role only, without terminal nor forwarding" {
  load_helpers
  [[ "$(sshd_dropin)" != *spillway-runner* ]]
  [ -x /usr/sbin/sshd ] || skip "no sshd"
  ROLES=runner
  ssh-keygen -q -t ed25519 -N '' -f "$BATS_TEST_TMPDIR/host"
  sshd_dropin > "$BATS_TEST_TMPDIR/10.conf"
  printf 'HostKey %s\nInclude %s\n' "$BATS_TEST_TMPDIR/host" "$BATS_TEST_TMPDIR/10.conf" > "$BATS_TEST_TMPDIR/sshd_config"
  local runner operator
  runner=$(/usr/sbin/sshd -T -f "$BATS_TEST_TMPDIR/sshd_config" -C user=spillway-runner,host=c,addr=100.64.0.1 | tr '[:upper:]' '[:lower:]')
  operator=$(/usr/sbin/sshd -T -f "$BATS_TEST_TMPDIR/sshd_config" -C user=spillway-operator,host=c,addr=100.64.0.1 | tr '[:upper:]' '[:lower:]')
  local l
  for l in 'allowusers spillway-runner' 'permittty no' 'allowtcpforwarding no' 'permittunnel no' 'permituserrc no' \
      'x11forwarding no' 'allowagentforwarding no' 'allowstreamlocalforwarding no' 'authenticationmethods publickey'; do
    grep -qx "$l" <<< "$runner"
  done
  grep -qx 'permittty yes' <<< "$operator"
}

# --- Run queue clients -------------------------------------------------------

# client <name> [<first line>]: a client with a new key
client() {
  mkdir -p "$BATS_TEST_TMPDIR/clients"
  [ -e "$BATS_TEST_TMPDIR/$1.pub" ] || ssh-keygen -q -t ed25519 -N '' -C "runq agent@$1" -f "$BATS_TEST_TMPDIR/$1"
  { [ -z "${2:-}" ] || echo "$2"; cat "$BATS_TEST_TMPDIR/$1.pub"; } > "$BATS_TEST_TMPDIR/clients/$1.pub"
  chmod 644 "$BATS_TEST_TMPDIR/clients/$1.pub"
}
blob() { cut -d' ' -f2 "$BATS_TEST_TMPDIR/$1.pub"; }

@test "clients: one restricted line per key, named after its file, that ssh-keygen accepts" {
  load_helpers
  client dev-1
  client dev-2 '# from: 100.64.0.10, fd7a:115c:a1e0::5'
  runner_keys "$BATS_TEST_TMPDIR/clients" > "$BATS_TEST_TMPDIR/keys"
  [ "$(cat "$BATS_TEST_TMPDIR/keys")" = "restrict,command=\"/usr/local/lib/spillway/runq/runq-gate dev-1\",from=\"100.64.0.0/10,fd7a:115c:a1e0::/48\" ssh-ed25519 $(blob dev-1) runq dev-1
restrict,command=\"/usr/local/lib/spillway/runq/runq-gate dev-2\",from=\"100.64.0.10,fd7a:115c:a1e0::5\" ssh-ed25519 $(blob dev-2) runq dev-2" ]
  [ "$(ssh-keygen -l -f "$BATS_TEST_TMPDIR/keys" | wc -l)" -eq 2 ]
  # No client is not an error.
  run runner_keys "$BATS_TEST_TMPDIR/none"; [ "$status" -eq 0 ]; [ -z "$output" ]
}

@test "clients: nothing but a bare ed25519 key and a leading from is accepted" {
  load_helpers
  client dev-1
  local file="$BATS_TEST_TMPDIR/clients/dev-1.pub" key bad
  key=$(cat "$file")
  for bad in "command=\"sh\" $key" "restrict $key" "ssh-rsa AAAAB3Nza x" "$key"$'\n'"# from: 100.64.0.1" \
      "$key"$'\n'"$key" "# only a comment" "${key/ssh-ed25519/ssh-ed25519 }" "#from: 0.0.0.0/0"$'\n'"$key"; do
    printf '%s\n' "$bad" > "$file"
    run runner_keys "$BATS_TEST_TMPDIR/clients"
    [ "$status" -ne 0 ] || { echo "accepted: $bad"; return 1; }
    [[ "$output" == *"dev-1.pub"* ]]
  done
  # The comment of a key never reaches the result.
  printf 'ssh-ed25519 %s ",command="sh\n' "$(blob dev-1)" > "$file"
  run runner_keys "$BATS_TEST_TMPDIR/clients"
  [ "$status" -eq 0 ]; [[ "$output" == *" runq dev-1" && "$output" != *'command="sh'* ]]
}

@test "clients: a wrong name, a link, a file others can write, a key given twice are refused" {
  load_helpers
  client dev-1
  local dir="$BATS_TEST_TMPDIR/clients" n
  for n in 'Dev' 'a b' 'x"y' '-a' 'a.b' "$(printf 'a%.0s' {1..64})"; do
    client ok; mv "$dir/ok.pub" "$dir/$n.pub"
    run runner_keys "$dir"; [ "$status" -ne 0 ] || { echo "accepted: $n"; return 1; }
    rm "${dir:?}/${n:?}.pub"
  done
  ln -s "$BATS_TEST_TMPDIR/dev-1.pub" "$dir/link.pub"
  run runner_keys "$dir"; [ "$status" -ne 0 ]
  rm "${dir:?}/link.pub"
  chmod 666 "$dir/dev-1.pub"; run runner_keys "$dir"; [ "$status" -ne 0 ]; chmod 644 "$dir/dev-1.pub"
  cp "$dir/dev-1.pub" "$dir/dev-2.pub"
  run runner_keys "$dir"; [ "$status" -ne 0 ]; [[ "$output" == *"already there"* ]]
}

@test "clients: from stays inside the tailnet" {
  load_helpers
  local a
  for a in 100.64.0.1 100.127.255.255 100.100.0.0/16 100.64.0.0/10 fd7a:115c:a1e0::1 fd7a:115c:a1e0:ab::/64; do
    [ "$(tailnet_only " $a")" = "$a" ]
  done
  for a in '' 0.0.0.0/0 100.63.0.1 100.128.0.1 100.64.0.0/9 100.64.0.1/24 192.0.2.1 fd7a:115c:a1e1::1 ::/0 \
      fd7a:115c:a1e0::/47 '100.64.0.1,' '*' '!100.64.0.1' 100.64.0.1/33 '100.64.0.1"' 100.64.1 host ::ffff:100.64.0.1; do
    run tailnet_only "$a"; [ "$status" -ne 0 ] || { echo "accepted: $a"; return 1; }
  done
}

@test "keys: an installed line that no source has stops the script, unless it may be dropped" {
  load_helpers
  client dev-1; client dev-2
  local dir="$BATS_TEST_TMPDIR/clients" installed="$BATS_TEST_TMPDIR/installed" new="$BATS_TEST_TMPDIR/new"
  runner_keys "$dir" > "$installed"
  # A client this script wrote and whose file is gone: removed, not unknown.
  rm "${dir:?}/dev-2.pub"; runner_keys "$dir" > "$new"
  refuse_unknown_keys "$installed" "$new"
  # A line added by hand, even with a known key in its comment.
  local by_hand
  by_hand="restrict,command=\"/home/x/runq/bin/runq-gate\" ssh-ed25519 $(blob dev-2) $(blob dev-1)"
  echo "$by_hand" >> "$installed"
  run refuse_unknown_keys "$installed" "$new"
  [ "$status" -ne 0 ]; [[ "$output" == *"$by_hand"* && "$output" != *"runq dev-2"* ]]
  SPILLWAY_DROP_UNKNOWN_KEYS=yes refuse_unknown_keys "$installed" "$new"
  refuse_unknown_keys "$BATS_TEST_TMPDIR/missing" "$new"
}

# orchestrator <name> <leading lines>: a remote orchestrator with a new key
orchestrator() {
  client "$1"
  mkdir -p "$BATS_TEST_TMPDIR/orchestrators"
  { printf '%s\n' "$2"; cat "$BATS_TEST_TMPDIR/$1.pub"; } > "$BATS_TEST_TMPDIR/orchestrators/$1.pub"
  chmod 644 "$BATS_TEST_TMPDIR/orchestrators/$1.pub"
}

@test "orchestrators: one restricted line per key, for the projects of its file" {
  load_helpers
  local dir="$BATS_TEST_TMPDIR/orchestrators"
  orchestrator orch-1 '# projects: demo-site  shop/api'
  orchestrator orch-2 $'# from: 100.64.0.10\n# projects: blog'
  orchestrator_keys "$dir" > "$BATS_TEST_TMPDIR/keys"
  [ "$(cat "$BATS_TEST_TMPDIR/keys")" = "restrict,command=\"/usr/local/bin/spillway-env gate orchestrator demo-site shop/api\",from=\"100.64.0.0/10,fd7a:115c:a1e0::/48\" ssh-ed25519 $(blob orch-1) orchestrator orch-1
restrict,command=\"/usr/local/bin/spillway-env gate orchestrator blog\",from=\"100.64.0.10\" ssh-ed25519 $(blob orch-2) orchestrator orch-2" ]
  [ "$(ssh-keygen -l -f "$BATS_TEST_TMPDIR/keys" | wc -l)" -eq 2 ]
}

@test "orchestrators: the projects are plain names, given once, before the key" {
  load_helpers
  local dir="$BATS_TEST_TMPDIR/orchestrators" bad
  for bad in '' '# projects:' '# projects: a"b' "# projects: a'b" '# projects: a;id' '# projects: $(id)' '# projects: a`id`' \
      '# projects: a\ b' '# projects: a,b' '# projects: -x' '# projects: -n a' '# projects: -e a' $'# projects: a\r' '# projects: ../x' '# projects: a/b/c' '# projects: *' \
      $'# projects: a\n# projects: b' $'# note\n# projects: a' $'# projects: a\n# from: 0.0.0.0/0'; do
    orchestrator orch-1 "$bad"
    run orchestrator_keys "$dir"
    [ "$status" -ne 0 ] || { echo "accepted: $bad: $output"; return 1; }
    [[ "$output" != *restrict* ]]
  done
  # For a run queue client, it is a comment.
  client dev-1 '# projects: a"b'
  run runner_keys "$BATS_TEST_TMPDIR/clients"
  [ "$status" -eq 0 ]; [[ "$output" == *'runq-gate dev-1"'* ]]
}

@test "orchestrators: their lines come and go, the keys that open a shell stay" {
  load_helpers
  local dir="$BATS_TEST_TMPDIR/orchestrators" installed="$BATS_TEST_TMPDIR/installed" by_hand
  orchestrator orch-1 '# projects: demo'
  client shell
  { authorized_keys "$BATS_TEST_TMPDIR/shell.pub"; orchestrator_keys "$dir"; } > "$installed"
  [ "$(not_orchestrators "$installed")" = "$(authorized_keys "$BATS_TEST_TMPDIR/shell.pub")" ]
  # Its file is gone: not an unknown key.
  refuse_unknown_keys "$installed" "$BATS_TEST_TMPDIR/shell.pub"
  # Added by hand with other options: kept by one, reported by the other.
  by_hand="command=\"$ENV_GATE demo\" ssh-ed25519 $(blob orch-1) orchestrator orch-1"
  echo "$by_hand" >> "$installed"
  not_orchestrators "$installed" | grep -qxF "$by_hand"
  run refuse_unknown_keys "$installed" "$BATS_TEST_TMPDIR/shell.pub"
  [ "$status" -ne 0 ]
  # A file with nothing else is not an error.
  orchestrator_keys "$dir" > "$installed"
  run not_orchestrators "$installed"; [ "$status" -eq 0 ]; [ -z "$output" ]
}

@test "keys: a key that opens a shell must be bare" {
  load_helpers
  client dev-1
  bare_keys "$BATS_TEST_TMPDIR/dev-1.pub"
  sed 's/^/no-pty /' "$BATS_TEST_TMPDIR/dev-1.pub" > "$BATS_TEST_TMPDIR/opt.pub"
  run bare_keys "$BATS_TEST_TMPDIR/opt.pub"; [ "$status" -ne 0 ]
}

@test "bootstrap.sh keys needs none of the settings of a full run; other words are refused" {
  run bash "$B" key; [ "$status" -eq 2 ]
  [ "$EUID" -ne 0 ] || skip "would read this machine"
  run env -u SPILLWAY_PUBKEY_FILE -u SPILLWAY_ENV_NAME -u SPILLWAY_TS_HOSTNAME bash "$B" keys
  [ "$status" -ne 0 ]; [[ "$output" == *"run as root"* ]]
  # Whoever revokes a key must not take a failure for a success.
  [[ "$output" == *"NOTHING WAS REVOKED"* ]]
}

# --- Run queue files ---------------------------------------------------------

@test "env.sh: system folders, and those of the tools that no other account can change" {
  load_helpers
  mkdir -p "$BATS_TEST_TMPDIR/node/bin" "$BATS_TEST_TMPDIR/empty/bin"
  touch "$BATS_TEST_TMPDIR/node/bin/node"; chmod 755 "$BATS_TEST_TMPDIR/node/bin/node"
  run root_only "$BATS_TEST_TMPDIR/node/bin"; [ "$status" -ne 0 ]   # under a folder open to all
  root_only /usr/bin
  run --separate-stderr env_sh "$BATS_TEST_TMPDIR/node/bin" "$BATS_TEST_TMPDIR/empty/bin" '/opt/*/bin'
  [ "${lines[0]}" = "$ENV_MARKER" ]; [ "${lines[-1]}" = 'export PATH=/usr/local/bin:/usr/bin:/bin' ]
  [[ "$stderr" == *"another account can change it"* ]]
  root_only() { true; }
  run env_sh "$BATS_TEST_TMPDIR/node/bin" "$BATS_TEST_TMPDIR/empty/bin"
  [ "${lines[-1]}" = "export PATH=$BATS_TEST_TMPDIR/node/bin:/usr/local/bin:/usr/bin:/bin" ]
}

@test "put_file: replaced at once with its mode, an identical file is not touched" {
  load_helpers
  local f="$BATS_TEST_TMPDIR/f" inode
  put_file "$f" 644 <<< one; [ "$(cat "$f")" = one ]; [ "$(stat -c %a "$f")" = 644 ]
  inode=$(stat -c %i "$f")
  run put_file "$f" 644 <<< one; [ -z "$output" ]; [ "$(stat -c %i "$f")" = "$inode" ]
  put_file "$f" 755 <<< one; [ "$(stat -c %a "$f")" = 755 ]
  [ "$(ls "$BATS_TEST_TMPDIR"/f* | wc -l)" -eq 1 ]
}
