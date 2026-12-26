#!/usr/bin/env bats
# Tests for migrations/0005-operator-account.sh on throwaway /etc folders. The account tools are
# stubs over two files (accounts and groups): nothing here touches root or a real account.

bats_require_minimum_version 1.5.0

setup() {
  T="$BATS_TEST_TMPDIR"
  M="$BATS_TEST_DIRNAME/../migrations/0005-operator-account.sh"
  export SPILLWAY_TEST_MODE=1 SPILLWAY_ETC="$T/etc" SPILLWAY_AGENT_USER=spillway-agent \
    SPILLWAY_KEYS_DIR="$T/keys" SPILLWAY_SSHD_DROPIN="$T/sshd/10-spillway.conf" SPILLWAY_PAM_DIR="$T/pam" \
    SPILLWAY_POLKIT_DIR="$T/polkit" SPILLWAY_LOGINUID_FILE="$T/loginuid" SPILLWAY_SHADOW="$T/shadow" T
  mkdir -p "$T"/{etc,keys,sshd,pam,stub,homes}
  printf 'SPILLWAY_ENV_NAME=dev-server-1\n' > "$T/etc/environment.conf"
  printf '4\n' > "$T/etc/layout-version"
  printf 'auth sufficient pam_rootok.so\nauth       required   pam_wheel.so use_uid group=su-users\n' > "$T/pam/su"
  printf 'session    required     pam_loginuid.so\n' > "$T/pam/sshd"
  printf 'root:$y$hash:1::::::\n' > "$T/shadow"
  printf 'AuthorizedKeysFile %s/%%u\nPermitRootLogin no\nAllowUsers spillway-agent\nAllowTcpForwarding local\n' "$T/keys" \
    > "$T/sshd/10-spillway.conf"
  ssh-keygen -q -t ed25519 -N '' -C agent -f "$T/agent"; ssh-keygen -q -t ed25519 -N '' -C op -f "$T/op"
  printf 'from="100.64.0.0/10" %s\n' "$(cat "$T/agent.pub")" > "$T/keys/spillway-agent"
  echo 'spillway-agent 1000' > "$T/accounts"
  printf 'spillway-agent:x:1000:\nsu-users:x:1001:spillway-agent\n' > "$T/group"
  stubs
  export PATH="$T/stub:$PATH"
}

stub() { printf '#!/usr/bin/env bash\n%s\n' "$2" > "$T/stub/$1"; chmod +x "$T/stub/$1"; }
stubs() {
  stub getent 'if [[ $1 == group ]]; then grep "^$2:" "$T/group"; else
    uid=$(awk -v u="$2" "\$1==u{print \$2}" "$T/accounts"); [[ -n $uid ]] && echo "$2:x:$uid:$uid::$T/homes/$2:/bin/bash"; fi'
  stub id 'u=${2:-spillway-agent}; case $1 in
    -u) awk -v u="$u" "\$1==u{print \$2}" "$T/accounts" | grep . ;;
    -gn) echo "$u" ;;
    -nG) awk -F: -v u="$u" "\$1==u || (\",\"\$4\",\") ~ (\",\"u\",\"){printf \"%s \", \$1}" "$T/group"; echo ;; esac'
  stub useradd 'u=${@: -1}; echo "$u 1002" >> "$T/accounts"; echo "$u:x:1002:" >> "$T/group"; mkdir -p "$T/homes/$u"'
  stub usermod '[[ $1 == -aG ]] || exit 0
    awk -F: -v OFS=: -v g="$2" -v u="$3" "\$1==g && (\",\"\$4\",\") !~ (\",\"u\",\"){\$4=(\$4==\"\"?u:\$4\",\"u)}1" "$T/group" > "$T/group.new"
    mv "$T/group.new" "$T/group"'
  stub gpasswd 'awk -F: -v OFS=: -v g="$3" -v m="$2" "\$1==g{\$4=m}1" "$T/group" > "$T/group.new"; mv "$T/group.new" "$T/group"'
  stub chown 'echo "$*" >> "$T/chown.log"'
  stub sshd '[[ ! -e "$T/sshd-broken" ]]'
  stub systemctl 'echo "$*" >> "$T/systemctl.log"'
  stub sudo 'echo "User is not allowed to run sudo"'
}

su_members() { sed -n 's/^su-users:x:1001://p' "$T/group"; }

# operator <answers...>: apply in the background, fed through a pipe, up to the confirmation
start_apply() {
  mkfifo "$T/in"
  bash "$M" apply < "$T/in" > "$T/out" 2>&1 &
  APPLY=$!
  exec 7> "$T/in"
  printf 'spillway-operator\n%s\n' "$(cat "$T/op.pub")" >&7
  local i
  for ((i = 0; i < 200; i++)); do
    grep -q 'confirm$' "$T/out" && return 0
    sleep 0.05
  done
  cat "$T/out" >&2
  return 1
}

@test "0005 plan and check: change nothing" {
  local before; before=$(find "$T/etc" "$T/keys" "$T/sshd" "$T/group" "$T/accounts" -type f -exec sha256sum {} + | sort)
  run bash "$M" check; [ "$status" -eq 0 ]
  run bash "$M" plan
  [ "$status" -eq 0 ]; [[ "$output" == *"remove-su spillway-agent"* && "$output" == *"WAIT for your confirmation"* ]]
  [ "$(find "$T/etc" "$T/keys" "$T/sshd" "$T/group" "$T/accounts" -type f -exec sha256sum {} + | sort)" = "$before" ]
}

@test "0005 apply: su is removed only after a confirmation from the new account" {
  start_apply
  # Everything added, nothing removed.
  [ "$(su_members)" = spillway-agent,spillway-operator ]
  grep -qx 'AllowUsers spillway-agent spillway-operator' "$SPILLWAY_SSHD_DROPIN"
  [ ! -e "$T/polkit" ]
  # Pressing Enter without the confirmation changes nothing.
  echo >&7
  # From the agent account's login: refused.
  echo 1000 > "$T/loginuid"
  run bash "$M" confirm
  [ "$status" -ne 0 ]; [[ "$output" == *"does not come from a login of spillway-operator"* ]]
  echo >&7; sleep 0.2
  [ "$(su_members)" = spillway-agent,spillway-operator ]
  echo 1002 > "$T/loginuid"
  run bash "$M" confirm
  [ "$status" -eq 0 ]; [[ "$output" == *SHA256:* ]]
  echo >&7; exec 7>&-
  wait "$APPLY"
  [ "$(su_members)" = spillway-operator ]
  grep -q 'unix-user:spillway-operator' "$T/polkit/00-spillway-admin.rules"
  grep -qx 'SPILLWAY_OPERATOR_USER=spillway-operator' "$T/etc/environment.conf"
  [ "$(stat -c %a "$T/keys/spillway-operator")" = 640 ]
  grep -qx "root:spillway-operator $T/keys/spillway-operator" "$T/chown.log"
  [ "$(stat -c %a "$T/homes/spillway-operator")" = 700 ]
  [ "$(tail -n3 "$SPILLWAY_SSHD_DROPIN")" = "Match User spillway-operator
    AllowTcpForwarding no
    PermitTunnel no" ]
}

@test "0005 apply: aborted or cut off, both ways in are kept" {
  start_apply
  echo abort >&7; exec 7>&-
  run wait "$APPLY"; [ "$status" -ne 0 ]
  [ "$(su_members)" = spillway-agent,spillway-operator ]
  [ ! -e "$T/polkit" ]
  # A second run asks for no name and no key; end of input is not a confirmation.
  run bash "$M" apply < /dev/null
  [ "$status" -ne 0 ]; [[ "$output" == *"both ways in are kept"* ]]
  [ "$(su_members)" = spillway-agent,spillway-operator ]
  [ "$(grep -c '^Match ' "$SPILLWAY_SSHD_DROPIN")" -eq 1 ]
}

@test "0005 apply: an old confirmation does not count" {
  echo 1002 > "$T/etc/operator-account-confirmed"
  start_apply
  echo >&7; exec 7>&-
  run wait "$APPLY"; [ "$status" -ne 0 ]
  [ "$(su_members)" = spillway-agent,spillway-operator ]
}

@test "0005 apply: when the polkit rule cannot be written, su is not removed" {
  mkdir -p "$T/polkit/00-spillway-admin.rules"
  start_apply
  echo 1002 > "$T/loginuid"; bash "$M" confirm >/dev/null
  echo >&7; exec 7>&-
  run wait "$APPLY"; [ "$status" -ne 0 ]
  [ "$(su_members)" = spillway-agent,spillway-operator ]
}

@test "0005 revert: su goes back to who had it, the polkit rule leaves, layout v4" {
  start_apply
  echo 1002 > "$T/loginuid"; bash "$M" confirm >/dev/null
  echo >&7; exec 7>&-; wait "$APPLY"
  echo 5 > "$T/etc/layout-version"
  run bash "$M" revert
  [ "$status" -eq 0 ]
  [ "$(su_members)" = spillway-operator,spillway-agent ]
  [ ! -e "$T/polkit/00-spillway-admin.rules" ]
  [ "$(cat "$T/etc/layout-version")" = 4 ]
  run bash "$M" revert; [ "$status" -ne 0 ]
}

@test "0005 apply: the agent's key is refused for the operator, nothing is removed" {
  run bash "$M" apply <<< "spillway-operator
$(cat "$T/agent.pub")"
  [ "$status" -ne 0 ]; [[ "$output" == *"use a separate key"* ]]
  [ ! -e "$T/keys/spillway-operator" ]
  [ "$(su_members)" = spillway-agent ]
}

@test "0005 apply: a configuration sshd refuses is put back" {
  touch "$T/sshd-broken"
  local before; before=$(cat "$SPILLWAY_SSHD_DROPIN")
  run bash "$M" apply <<< "spillway-operator
$(cat "$T/op.pub")"
  [ "$status" -ne 0 ]
  [ "$(cat "$SPILLWAY_SSHD_DROPIN")" = "$before" ]; [ ! -e "$T/systemctl.log" ]
}

@test "0005 check: refuses a shared group, a sudo member, a root without password" {
  echo 'spillway-operator 1002' >> "$T/accounts"
  echo 'sudo:x:27:spillway-operator' >> "$T/group"
  run bash "$M" check; [ "$status" -ne 0 ]; [[ "$output" == *"group sudo"* ]]
  sed -i '/^sudo:/d' "$T/group"
  echo 'spillway-operator:x:1002:spillway-agent' >> "$T/group"
  run bash "$M" check; [ "$status" -ne 0 ]; [[ "$output" == *"spillway-agent is in the group spillway-operator"* ]]
  sed -i '/^spillway-operator:/d' "$T/group"
  printf 'root:!:1::::::\n' > "$T/shadow"
  run bash "$M" check; [ "$status" -ne 0 ]; [[ "$output" == *"root has no password"* ]]
}

@test "0005: its sshd lines are those of bootstrap.sh" {
  start_apply
  echo abort >&7; exec 7>&-; run wait "$APPLY"
  export SPILLWAY_PUBKEY_FILE=/dev/null SPILLWAY_ENV_NAME=a SPILLWAY_DEV_DOMAIN=a.example SPILLWAY_OPERATOR=b SPILLWAY_TS_HOSTNAME=a
  local boot
  boot=$(unset SPILLWAY_AGENT_USER; source "$BATS_TEST_DIRNAME/../vps/bootstrap.sh"; sshd_dropin)
  [ "$(sed -n '/^Match /,$p' <<< "$boot")" = "$(sed -n '/^Match /,$p' "$SPILLWAY_SSHD_DROPIN")" ]
  grep -qxF "$(grep '^AllowUsers' "$SPILLWAY_SSHD_DROPIN")" <<< "$boot"
}
