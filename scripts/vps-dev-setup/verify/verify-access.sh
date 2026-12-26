#!/usr/bin/env bash
# Verify SSH access and hardening on the Spillway VPS. Run from a client machine.
#
#   export SPILLWAY_HOST=dev-server-1           # the environment, as in ~/.ssh/config
#   ./verify-access.sh                          # Tailnet checks
#   SPILLWAY_PUBLIC_IP=203.0.113.10 ./verify-access.sh   # + public exposure checks
#   SPILLWAY_RUNQ_PROJECT=<project> ./verify-access.sh   # + push check of the run queue; the project
#                                               # must be initialised on the runner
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
check "authorized keys not writable"          remote "test ! -w /etc/ssh/authorized_keys/$AGENT_USER"
check "/etc/spillway readable, not writable"  remote 'test -x /etc/spillway && test ! -w /etc/spillway'
check "environment.conf readable, not writable" remote 'test -r /etc/spillway/environment.conf && test ! -w /etc/spillway/environment.conf'
# Either name: the environment may not have run migration 0004 yet.
check "environment.conf sets SPILLWAY_MAX_WORKSPACES" remote 'grep -qE "^(SPILLWAY_)?MAX_WORKSPACES=[0-9]+\$" /etc/spillway/environment.conf'
check "environment.conf sets SPILLWAY_ENV_NAME"     remote 'grep -qE "^(SPILLWAY_)?ENV_NAME=" /etc/spillway/environment.conf'
check "ptrace restricted (yama scope >= 1)"   remote 'test "$(cat /proc/sys/kernel/yama/ptrace_scope)" -ge 1'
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
