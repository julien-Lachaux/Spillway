#!/usr/bin/env bats
# Tests for migrations/0006-runner-account.sh on throwaway folders. The account tools are stubs
# over two files (accounts and groups), and runuser runs the command as the current user:
# nothing here touches root or a real account.

bats_require_minimum_version 1.5.0

setup() {
  T="$BATS_TEST_TMPDIR"
  AREA="$BATS_TEST_DIRNAME/.."
  M="$AREA/migrations/0006-runner-account.sh"
  unset SPILLWAY_RUNQ_HOME SPILLWAY_RUNNER_USER SPILLWAY_ROLES
  export SPILLWAY_TEST_MODE=1 SPILLWAY_ETC="$T/etc" SPILLWAY_AGENT_USER=spillway-agent \
    SPILLWAY_AGENT_HOME="$T/homes/spillway-agent" SPILLWAY_KEYS_DIR="$T/keys" \
    SPILLWAY_SSHD_DROPIN="$T/sshd/10-spillway.conf" SPILLWAY_RUNQ_LIB="$T/lib/runq" \
    SPILLWAY_RUNQ_STATE="$T/var/runq" T
  mkdir -p "$T"/{etc,keys,sshd,stub,homes/spillway-agent,lib/runq,var}
  cp "$AREA/runq/server/runq" "$AREA/runq/server/runq-gate" "$T/lib/runq/"
  cp "$AREA/bin/spillway-settings.sh" "$T/lib/runq/spillway-settings"
  printf 'SPILLWAY_ENV_NAME=runner-1\n# mine\nSPILLWAY_MAX_RUNS=2\n' > "$T/etc/environment.conf"
  printf 'AuthorizedKeysFile %s/%%u\nAllowUsers spillway-agent spillway-operator\nMatch User spillway-operator\n    AllowTcpForwarding no\n    PermitTunnel no\n' \
    "$T/keys" > "$SPILLWAY_SSHD_DROPIN"
  local k
  for k in shell one two; do ssh-keygen -q -t ed25519 -N '' -C "runq agent@Client_$k" -f "$T/$k"; done
  {
    echo '# Managed by spillway bootstrap.sh'
    printf 'from="100.64.0.0/10",no-user-rc %s\n' "$(cat "$T/shell.pub")"
    printf 'restrict,command="/home/spillway-agent/runq/bin/runq-gate",from="100.64.0.10" %s\n' "$(cat "$T/one.pub")"
    printf 'command="/home/spillway-agent/runq/bin/runq-gate",restrict %s\n' "$(cat "$T/two.pub")"
  } > "$T/keys/spillway-agent"
  chmod 640 "$T/keys/spillway-agent"
  printf 'spillway-agent 1000\nspillway-operator 1002\n' > "$T/accounts"
  printf 'spillway-agent:x:1000:\nspillway-operator:x:1002:\n' > "$T/group"
  # The queue as it was installed by hand, with one project.
  OLD="$SPILLWAY_AGENT_HOME/runq"
  mkdir -p "$OLD"/{bin,queue/tickets,projects/toy,logs}
  git init -q --bare "$OLD/repos/toy.git"
  git -C "$OLD/repos/toy.git" config core.hooksPath "$OLD/repos/toy.git/hooks"
  echo 'TIMEOUT_MIN=5' > "$OLD/projects/toy/project.conf"
  printf '#!/bin/sh\n' > "$OLD/projects/toy/prepare"; chmod 755 "$OLD/projects/toy/prepare"
  stubs
  export PATH="$T/stub:$PATH"
}

stub() { printf '#!/usr/bin/env bash\n%s\n' "$2" > "$T/stub/$1"; chmod +x "$T/stub/$1"; }
stubs() {
  stub getent 'uid=$(awk -v u="$2" "\$1==u{print \$2}" "$T/accounts"); [[ -n $uid ]] && echo "$2:x:$uid:$uid::$T/homes/$2:/bin/sh"'
  stub id 'case $1 in
    -u) awk -v u="$2" "\$1==u{print \$2}" "$T/accounts" | grep . ;;
    -gn) echo "$2" ;; esac'
  stub useradd 'u=${@: -1}; echo "$u 1003" >> "$T/accounts"; mkdir -p "$T/homes/$u"; echo "useradd $*" >> "$T/accounts.log"'
  stub usermod 'echo "usermod $*" >> "$T/accounts.log"'
  stub gpasswd 'echo "gpasswd $*" >> "$T/accounts.log"'
  stub chown 'echo "$*" >> "$T/chown.log"'
  stub runuser '[[ $1 == -u && $3 == -- ]] || exit 9; echo "$2" >> "$T/runuser.log"; shift 3; exec "$@"'
  stub sshd '[[ ! -e "$T/sshd-broken" ]]'
  stub systemctl 'echo "$*" >> "$T/systemctl.log"'
}

apply() { bash "$M" apply <<< $'dev-1\n\nn'; }   # a name, the default of the second, not a dev one
blob() { cut -d' ' -f2 "$T/$1.pub"; }
snapshot() { find "$T/etc" "$T/keys" "$T/sshd" "$T/var" "$T/homes" "$T/accounts" -type f -exec sha256sum {} + | sort; }

@test "0006 plan and check: change nothing" {
  local before; before=$(snapshot)
  run bash "$M" check; [ "$status" -eq 0 ]; [ -z "$output" ]
  run bash "$M" plan
  [ "$status" -eq 0 ]; [[ "$output" == *"runner-account spillway-runner"* && "$output" == *"move-keys 2 client(s)"* ]]
  [ "$(snapshot)" = "$before" ]
}

@test "0006: nothing to do where no run queue was installed by hand" {
  sed -i '/runq-gate/d' "$T/keys/spillway-agent"; mv "$OLD" "$T/elsewhere"
  local before; before=$(snapshot)
  local sub
  for sub in check plan apply; do run bash "$M" "$sub" </dev/null; [ "$status" -eq 0 ]; done
  [[ "$output" == *"nothing to do"* ]]
  [ "$(snapshot)" = "$before" ]
}

@test "0006 apply: the clients, the projects and the settings move, the other keys stay" {
  run apply
  echo "$output"
  [ "$status" -eq 0 ]
  [ "$(cat "$T/etc/runner-clients/dev-1.pub")" = "# from: 100.64.0.10
ssh-ed25519 $(blob one)" ]
  [ "$(cat "$T/etc/runner-clients/client-two.pub")" = "ssh-ed25519 $(blob two)" ]
  # The agents' file keeps its other lines and its mode.
  [ "$(cat "$T/keys/spillway-agent")" = "# Managed by spillway bootstrap.sh
from=\"100.64.0.0/10\",no-user-rc $(cat "$T/shell.pub")" ]
  [ "$(stat -c %a "$T/keys/spillway-agent")" = 640 ]
  [ "$(cat "$T/etc/environment.conf")" = "SPILLWAY_ENV_NAME=runner-1
# mine
SPILLWAY_MAX_RUNS=2
SPILLWAY_ROLES=runner
SPILLWAY_RUNNER_USER=spillway-runner
SPILLWAY_RUNQ_HOME=$T/var/runq" ]
  # The state: the settings of the project with their modes, the repository with its own hooks.
  cmp "$OLD/projects/toy/project.conf" "$T/var/runq/projects/toy/project.conf"
  [ -x "$T/var/runq/projects/toy/prepare" ]
  [ "$(git -C "$T/var/runq/repos/toy.git" config core.hooksPath)" = "$T/var/runq/repos/toy.git/hooks" ]
  [ "$(cd "$T/var/runq" && stat -c '%n %a' queue logs repos work projects history.tsv | tr '\n' ' ')" \
    = "queue 2750 logs 2750 repos 700 work 700 projects 700 history.tsv 640 " ]
  # No password, no group, and a shell that reads nothing a run can write.
  grep -qxF 'usermod -s /bin/sh -p * -G  spillway-runner' "$T/accounts.log"
  # The old folder is copied by its owner, never read by root.
  [ "$(sort -u "$T/runuser.log" | tr '\n' ' ')" = "spillway-agent spillway-runner " ]
  [ -d "$OLD/repos/toy.git" ]
  # The moved queue answers.
  SPILLWAY_LIMITS_FILE="$T/etc/environment.conf" SSH_ORIGINAL_COMMAND="runq status" run "$T/lib/runq/runq-gate" dev-1
  [ "$status" -eq 0 ]; [[ "$output" == *empty* ]]
}

@test "0006 apply: a second run changes nothing" {
  apply
  local before; before=$(snapshot)
  run bash "$M" apply </dev/null
  [ "$status" -eq 0 ]; [[ "$output" == *"nothing to do"* ]]
  [ "$(snapshot)" = "$before" ]
}

@test "0006 apply: cut off during the questions, the clients keep their way in; run again, it ends" {
  local before; before=$(cat "$T/keys/spillway-agent")
  run bash "$M" apply <<< dev-1
  [ "$status" -ne 0 ]; [[ "$output" == *"nothing was removed"* ]]
  [ "$(cat "$T/keys/spillway-agent")" = "$before" ]
  # dev-1 is known: only the second name is asked, then the role.
  run bash "$M" apply <<< $'dev-2\ny'
  [ "$status" -eq 0 ]
  [ "$(ls "$T/etc/runner-clients" | tr '\n' ' ')" = "dev-1.pub dev-2.pub " ]
  grep -qx 'SPILLWAY_ROLES=dev,runner' "$T/etc/environment.conf"
}

@test "0006 apply: a wrong name or one already taken is asked again" {
  run bash "$M" apply <<< $'Dev 1\ndev-1\ndev-1\ndev-2\nn'
  [ "$status" -eq 0 ]
  [[ "$output" == *"Lowercase letters"* && "$output" == *"already taken"* ]]
  [ "$(ls "$T/etc/runner-clients" | tr '\n' ' ')" = "dev-1.pub dev-2.pub " ]
}

@test "0006 apply: a configuration sshd refuses is put back, the clients keep their way in" {
  touch "$T/sshd-broken"
  local sshd keys; sshd=$(cat "$SPILLWAY_SSHD_DROPIN") keys=$(cat "$T/keys/spillway-agent")
  run apply
  [ "$status" -ne 0 ]
  [ "$(cat "$SPILLWAY_SSHD_DROPIN")" = "$sshd" ]; [ "$(cat "$T/keys/spillway-agent")" = "$keys" ]
  [ ! -e "$T/systemctl.log" ]
}

@test "0006 check: refuses a run in the queue, another kind of key, a wide from, a key given twice" {
  local keys="$T/keys/spillway-agent" good; good=$(cat "$keys")
  refused() { run bash "$M" check; [ "$status" -ne 0 ] && [[ "$output" == *"$1"* ]] || { echo "$output"; return 1; }; }
  touch "$OLD/queue/tickets/1.x"; refused "runs are in the queue"; mv "$OLD/queue/tickets/1.x" "$T/"
  echo 'command="x/runq-gate" ssh-rsa AAAAB3Nza x' >> "$keys"; refused "only ssh-ed25519"
  printf '%s\n' "${good/100.64.0.10/0.0.0.0/0}" > "$keys"; refused "beyond the tailnet"
  printf '%s\n' "${good/100.64.0.10/fd7a:115c:a1e0::5,100.64.0.0/16}" > "$keys"; bash "$M" check
  printf '%s\n%s\n' "$good" "$(tail -n1 <<< "$good")" > "$keys"; refused "there twice"
  printf '%s\n' "$good" > "$keys"; mv "$T/lib/runq/runq-gate" "$T/"; refused "spillway-update once more"
}

@test "0006 check: refuses an account name already used for something else" {
  local n
  for n in root spillway-agent spillway-operator; do
    printf 'SPILLWAY_RUNNER_USER=%s\n' "$n" > "$T/etc/environment.conf"
    run bash "$M" check; [ "$status" -ne 0 ]; [[ "$output" == *"cannot be $n"* ]]
  done
  echo 'daemon 1' >> "$T/accounts"; echo SPILLWAY_RUNNER_USER=daemon > "$T/etc/environment.conf"
  run bash "$M" check; [ "$status" -ne 0 ]; [[ "$output" == *"system account"* ]]
}

@test "0006: its sshd lines, keys and env.sh are those of bootstrap.sh" {
  apply
  export SPILLWAY_PUBKEY_FILE=/dev/null SPILLWAY_ENV_NAME=a SPILLWAY_DEV_DOMAIN=a.example SPILLWAY_OPERATOR=b SPILLWAY_TS_HOSTNAME=a
  boot() { (unset SPILLWAY_AGENT_USER; ORIG=$PATH; source "$AREA/vps/bootstrap.sh"; PATH=$ORIG; RUNQ_LIB="$T/lib/runq" ROLES=runner; "$@"); }
  [ "$(boot sshd_dropin | sed -n '/^Match /,$p')" = "$(sed -n '/^Match /,$p' "$SPILLWAY_SSHD_DROPIN")" ]
  grep -qxF "$(grep '^AllowUsers' "$SPILLWAY_SSHD_DROPIN")" <<< "$(boot sshd_dropin)"
  [ "$(boot runner_keys "$T/etc/runner-clients")" = "$(grep -v '^#' "$T/keys/spillway-runner")" ]
  [ "$(boot env_sh /opt/*/bin 2>/dev/null)" = "$(cat "$T/var/runq/env.sh")" ]
}
