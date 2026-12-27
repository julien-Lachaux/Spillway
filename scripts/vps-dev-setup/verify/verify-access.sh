#!/usr/bin/env bash
# Verify SSH access and hardening on the Spillway VPS. Run from a client machine.
#
#   export SPILLWAY_HOST=dev-server-1           # the environment, as in ~/.ssh/config
#   ./verify-access.sh                          # Tailnet checks
#   SPILLWAY_PUBLIC_IP=203.0.113.10 ./verify-access.sh   # + public exposure checks
#   SPILLWAY_RUNQ_PROJECT=<project> ./verify-access.sh   # + push check of the run queue; the project
#                                               # must be initialised on the runner
#   SPILLWAY_OPERATOR_KEY=~/.ssh/spillway_operator ./verify-access.sh   # + login to the operator
#                                               # account (asks for the passphrase of the key)
set -uo pipefail

# Settings helper: next to this script when it was copied alone, else in the repo or installed.
for SETTINGS_LIB in "$(dirname "${BASH_SOURCE[0]}")"/{.,../bin}/spillway-settings.sh /usr/local/bin/spillway-settings; do
  [[ ! -r "$SETTINGS_LIB" ]] || break
done
# shellcheck source=../bin/spillway-settings.sh
. "$SETTINGS_LIB" || { echo "ERROR: copy bin/spillway-settings.sh next to this script" >&2; exit 1; }
adopt_former SPILLWAY_HOST SPILLWAY_PUBLIC_IP SPILLWAY_AGENT_USER SPILLWAY_KEY \
  SPILLWAY_RUNQ_PROJECT

HOST="${SPILLWAY_HOST:?set SPILLWAY_HOST to the SSH host of the environment, e.g. dev-server-1}"
SPILLWAY_PUBLIC_IP="${SPILLWAY_PUBLIC_IP:-}"
AGENT_USER="${SPILLWAY_AGENT_USER:-spillway-agent}"
KEY="${SPILLWAY_KEY:-$HOME/.ssh/spillway_vps}"
OPERATOR_USER="${SPILLWAY_OPERATOR_USER:-spillway-operator}"
RUNNER_USER="${SPILLWAY_RUNNER_USER:-spillway-runner}"
SPILLWAY_OPERATOR_KEY="${SPILLWAY_OPERATOR_KEY:-}"
SU_GROUP="${SPILLWAY_SU_GROUP:-su-users}"
SPILLWAY_RUNQ_PROJECT="${SPILLWAY_RUNQ_PROJECT:-}"

fails=0 skips=0
check() {
  local desc=$1; shift
  if "$@" &>/dev/null; then printf 'PASS  %s\n' "$desc"
  else printf 'FAIL  %s\n' "$desc"; fails=$((fails + 1)); fi
}
skip() { printf 'SKIP  %s\n' "$*"; skips=$((skips + 1)); }
not() { ! "$@"; }

ssh_opts=(-F /dev/null -o BatchMode=yes -o IdentitiesOnly=yes -o ConnectTimeout=5
          -o StrictHostKeyChecking=accept-new -o PreferredAuthentications=publickey)
ssh_to() { local host=$1 user=$2; shift 2; ssh "${ssh_opts[@]}" -i "$KEY" "$user@$host" "$@"; }
remote() { ssh_to "$HOST" "$AGENT_USER" "$@"; }
# The client always probes with the "none" method first; with -v it logs the
# methods the server still accepts. Every such line must list publickey only.
offered_methods_are_publickey_only() {
  local methods
  methods="$(ssh -v -F /dev/null -o BatchMode=yes -o PubkeyAuthentication=no \
      -o IdentitiesOnly=yes -o ConnectTimeout=5 "$AGENT_USER@$HOST" true 2>&1 \
    | sed -n 's/.*Authentications that can continue: //p' | tr -d '\r' | sort -u)"
  [[ "$methods" == "publickey" ]]
}

echo "== Authentication"
check "user logs in over Tailscale"           remote true
check "root SSH login rejected"               not ssh_to "$HOST" root true
check "server offers publickey only"          offered_methods_are_publickey_only

echo "== Privileges"
check "no sudo"                               not remote 'sudo -n true'
check "not in sudo/adm groups"                not remote 'id -nG | grep -qwE "sudo|adm"'
check "su requires the root password"         not remote 'su -c true root </dev/null'
check "su restricted by pam_wheel"            remote 'grep -qE "^auth\s+required\s+pam_wheel\.so" /etc/pam.d/su'
check "not in the su group"                   not remote "id -nG \"\$USER\" | grep -qw $SU_GROUP"
check "authorized keys not writable"          remote "test ! -w /etc/ssh/authorized_keys/$AGENT_USER"
check "/etc/spillway readable, not writable"  remote 'test -x /etc/spillway && test ! -w /etc/spillway'
check "environment.conf readable, not writable" remote 'test -r /etc/spillway/environment.conf && test ! -w /etc/spillway/environment.conf'
# Either name: the environment may not have run migration 0004 yet.
check "environment.conf sets SPILLWAY_MAX_WORKSPACES" remote 'grep -qE "^(SPILLWAY_)?MAX_WORKSPACES=[0-9]+\$" /etc/spillway/environment.conf'
check "environment.conf sets SPILLWAY_ENV_NAME"     remote 'grep -qE "^(SPILLWAY_)?ENV_NAME=" /etc/spillway/environment.conf'
check "ptrace restricted (yama scope >= 1)"   remote 'test "$(cat /proc/sys/kernel/yama/ptrace_scope)" -ge 1'

echo "== Operator account, seen from $AGENT_USER"
check "agent key refused for the operator"    not ssh_to "$HOST" "$OPERATOR_USER" true
# Runs on the environment (sent with declare -f). Every check needs the account to exist.
operator_probe() { # check operator
  local op=$2 home g d keys=/etc/ssh/authorized_keys/$2
  home=$(getent passwd "$op" | cut -d: -f6)
  [[ -n "$home" ]] || return 1
  case "$1" in
    groups)
      for g in $(id -nG "$USER"); do [[ " $(id -nG "$op") " != *" $g "* ]] || return 1; done ;;
    home) [[ -d "$home" && ! -r "$home" && ! -w "$home" && ! -x "$home" ]] ;;
    keys) [[ -e "$keys" && ! -r "$keys" && ! -w "$keys" ]] ;;
    path)
      for d in /etc /etc/profile.d /usr/local/sbin /usr/local/bin /usr/sbin /usr/bin \
          /usr/local/games /usr/games; do
        [[ ! -w "$d" ]] || return 1
      done ;;
    # pid 1 stands for any process of another account.
    process) [[ ! -r /proc/1/environ && ! -r /proc/1/mem ]] ;;
    socket) [[ ! -w /run/podman/podman.sock ]] ;;
    *) return 2 ;;
  esac
}
operator_remote() { remote "$(declare -f operator_probe); operator_probe $(printf '%q ' "$1" "$OPERATOR_USER")"; }
check "no group shared with the operator"     operator_remote groups
check "operator home closed"                  operator_remote home
check "operator keys neither read nor written" operator_remote keys
check "operator PATH and profile folders not writable" operator_remote path
check "no reading another account's process"  operator_remote process
check "engine socket of the machine closed"   operator_remote socket

if [[ -n "$SPILLWAY_OPERATOR_KEY" ]]; then
  echo "== Operator account"
  # No BatchMode: the key has a passphrase, typed here rather than kept in an ssh-agent.
  operator() {
    ssh -F /dev/null -o IdentitiesOnly=yes -o IdentityAgent=none -o ConnectTimeout=5 \
      -o PreferredAuthentications=publickey -i "$SPILLWAY_OPERATOR_KEY" "$OPERATOR_USER@$HOST" "$@"
  }
  check "operator logs in, in the su group, without sudo, home closed" operator \
    "id -nG | grep -qw $SU_GROUP && ! id -nG | grep -qwE 'sudo|adm' && ! sudo -n true 2>/dev/null && test \"\$(stat -c %a \"\$HOME\")\" = 700"
else
  skip "operator login: set SPILLWAY_OPERATOR_KEY to its private key"
fi

echo "== Forwarding"
local_forward_works() { # VS Code Remote-SSH / OpenCode need a tunnel to the VPS itself
  ssh "${ssh_opts[@]}" -i "$KEY" -W 127.0.0.1:22 "$AGENT_USER@$HOST" </dev/null 2>/dev/null | head -c 4 | grep -q '^SSH-'
}
check "local forwarding to the VPS allowed"   local_forward_works
check "forwarding to other hosts refused"     not ssh "${ssh_opts[@]}" -i "$KEY" -W 1.1.1.1:53 "$AGENT_USER@$HOST" </dev/null
# A refused -R makes ssh exit at once (255); an accepted one would keep the
# session open until the timeout (124).
remote_forward_refused() {
  timeout 15 ssh "${ssh_opts[@]}" -i "$KEY" -o ExitOnForwardFailure=yes -N \
    -R 127.0.0.1:0:127.0.0.1:22 "$AGENT_USER@$HOST" </dev/null
  [[ $? -eq 255 ]]
}
check "remote forwarding refused"             remote_forward_refused

echo "== Runtime"
check "lingering enabled"                     remote 'loginctl show-user "$USER" -p Linger | grep -q yes'
check "cgroup cpu controller delegated"       remote 'grep -qw cpu "/sys/fs/cgroup/user.slice/user-$(id -u).slice/user@$(id -u).service/cgroup.controllers"'
check "firewall table loaded"                 remote 'test -r /etc/nftables.conf && grep -q "table inet spillway" /etc/nftables.conf'
# As bootstrap.sh reads it: a file without the key means yes for a dev environment.
https_probe() {
  local conf=/etc/spillway/environment.conf redirect roles
  redirect=$(sed -n 's/^SPILLWAY_HTTPS_REDIRECT=//p' "$conf" | tail -n1)
  roles=$(sed -n 's/^SPILLWAY_ROLES=//p' "$conf" | tail -n1)
  roles=${roles//[[:space:]\"]/}
  if [[ -z "$redirect" ]]; then
    case ",${roles:-dev}," in *,dev,*) redirect=yes ;; *) redirect=no ;; esac
  fi
  echo "$redirect"
}
case "$(remote "$(declare -f https_probe); https_probe" 2>/dev/null)" in
  yes) check "HTTPS redirected to Traefik"    remote 'grep -q "tcp dport 443 redirect to :8443" /etc/nftables.conf' ;;
  no)  check "HTTPS closed by the firewall"   remote '! grep -qE "443" /etc/nftables.conf' ;;
  *)   check "SPILLWAY_HTTPS_REDIRECT readable" false ;;
esac

# Runs on the environment (sent with declare -f), as the agents' account: it reads the queue of a
# runner and changes nothing of it.
runner_probe() { # check account
  local home lib=/usr/local/lib/spillway/runq queue=/var/lib/spillway/runq f
  home=$(getent passwd "$2" | cut -d: -f6)
  case "$1" in
    role) if grep -qE '^SPILLWAY_ROLES=.*runner' /etc/spillway/environment.conf; then echo yes; else echo no; fi ;;
    account) [[ -n "$home" && ! -r "$home" && ! -x "$home" && " $(id -nG "$2") " == " $(id -gn "$2") " ]] ;;
    programs) for f in "$lib" "$lib"/{runq,runq-gate,spillway-settings} "$queue" "$queue/env.sh"; do
        [[ -r "$f" && ! -w "$f" && "$(stat -c %u "$f")" == 0 ]] || return 1
      done ;;
    queue) for f in "$queue/queue/tickets" "$queue/logs" "$queue/history.tsv"; do
        [[ -r "$f" && ! -w "$f" ]] || return 1
      done ;;
    projects) [[ -d "$queue/projects" && ! -r "$queue/projects" && ! -x "$queue/projects" ]] ;;
    *) return 2 ;;
  esac
}
runner_remote() { remote "$(declare -f runner_probe); runner_probe $(printf '%q ' "$1" "$RUNNER_USER")"; }
if [[ "$(runner_remote role 2>/dev/null)" == yes ]]; then
  echo "== Runner role, seen from $AGENT_USER"
  check "runner account closed, no group shared"  runner_remote account
  check "agent key refused for the runner"      not ssh_to "$HOST" "$RUNNER_USER" true
  check "queue programs and env.sh belong to root" runner_remote programs
  check "queue and logs readable, not writable" runner_remote queue
  check "projects of the runs closed"           runner_remote projects
fi

# Runs on the environment (sent with declare -f), which connects to its runner through the alias
# of runq-client-setup.sh. A refusal only counts with the runner's own message: a runner that
# does not answer fails every check instead of looking like a refusal.
runq_probe() { # check [project]
  local alias=runq-runner refused='runq: request refused' project=${2:-spillway-verify} out rc=0 tmp ref
  local ssh=(timeout 20 ssh -o BatchMode=yes -o ConnectTimeout=5)
  export GIT_SSH_COMMAND='ssh -o BatchMode=yes -o ConnectTimeout=5'
  case "$1" in
    configured) if [[ -f "$HOME/.ssh/config.d/runq.conf" ]]; then echo yes; else echo no; fi ;;
    status) "$HOME/.local/bin/runq-remote" status </dev/null ;;
    interactive)
      out=$("${ssh[@]}" -T "$alias" </dev/null 2>&1) || rc=$?
      [[ $rc -ne 0 && "$out" == *"$refused"* ]] ;;
    command)
      out=$("${ssh[@]}" "$alias" id </dev/null 2>&1) || rc=$?
      [[ $rc -ne 0 && "$out" == *"$refused"* ]] ;;
    terminal) # an accepted request, so that only the terminal is refused
      out=$("${ssh[@]}" -tt "$alias" 'runq status' </dev/null 2>&1) || rc=$?
      [[ "$out" == *"PTY allocation request failed"* ]] ;;
    forwarding) # -W connects through the tunnel at once; the refusal shows on the channel
      out=$("${ssh[@]}" -W 127.0.0.1:22 "$alias" </dev/null 2>&1) || rc=$?
      [[ $rc -ne 0 && "$out" == *"administratively prohibited"* ]] ;;
    read)
      out=$(timeout 20 git ls-remote "$alias:$project.git" </dev/null 2>&1) || rc=$?
      [[ $rc -ne 0 && "$out" == *"$refused"* ]] ;;
    push)
      tmp=$(mktemp -d) || return 1
      ref="refs/heads/spillway-verify-$$"
      git init -q "$tmp"
      git -C "$tmp" -c user.name=verify -c user.email=verify@localhost -c core.hooksPath=/dev/null \
        commit -q --allow-empty -m verify
      out=$(timeout 60 git -C "$tmp" push --no-verify "$alias:$project.git" "HEAD:$ref" </dev/null 2>&1) || rc=$?
      # Wrongly accepted: do not leave the branch on the runner.
      [[ $rc -ne 0 ]] || git -C "$tmp" push -q --no-verify "$alias:$project.git" ":$ref" </dev/null
      rm -rf "$tmp"
      [[ $rc -ne 0 && "$out" == *"only refs/runq/* references are accepted"* ]] ;;
    *) return 2 ;;
  esac
}
runq_remote_probe() { remote "$(declare -f runq_probe); runq_probe $(printf '%q ' "$@")"; }

echo "== Run queue (from the environment to its runner)"
case "$(runq_remote_probe configured 2>/dev/null)" in
  yes)
    check "runq status accepted"                runq_remote_probe status
    check "interactive session refused"         runq_remote_probe interactive
    check "free command refused"                runq_remote_probe command
    check "terminal refused"                    runq_remote_probe terminal
    check "port forwarding refused"             runq_remote_probe forwarding
    check "repository read refused"             runq_remote_probe read "$SPILLWAY_RUNQ_PROJECT"
    if [[ -n "$SPILLWAY_RUNQ_PROJECT" ]]; then
      check "push to refs/heads/* refused"      runq_remote_probe push "$SPILLWAY_RUNQ_PROJECT"
    else
      skip "push to refs/heads/* refused: set SPILLWAY_RUNQ_PROJECT to a project initialised on the runner"
    fi ;;
  no) skip "7 run queue checks: no runner configured on $HOST (see runq-client-setup.sh)" ;;
  *) check "run queue configuration readable"   false ;;
esac

if [[ -n "$SPILLWAY_PUBLIC_IP" ]]; then
  echo "== Public exposure ($SPILLWAY_PUBLIC_IP)"
  check "port 22 closed on public IP"         not timeout 5 bash -c "exec 3<>/dev/tcp/$SPILLWAY_PUBLIC_IP/22"
  check "port 443 closed on public IP"        not timeout 5 bash -c "exec 3<>/dev/tcp/$SPILLWAY_PUBLIC_IP/443"
fi

echo
if (( fails > 0 )); then echo "$fails check(s) failed"; exit 1; fi
if (( skips > 0 )); then echo "All checks run passed, $skips line(s) skipped"; else echo "All checks passed"; fi
