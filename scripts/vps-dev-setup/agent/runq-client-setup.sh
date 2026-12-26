#!/usr/bin/env bash
# Link this dev environment to a runner's run queue (runq, see specs/spec-runq.md):
#
#   - a dedicated ed25519 key, ~/.ssh/runq_ed25519, created once and never regenerated. It has
#     no passphrase because git hooks use it without a terminal: any process of this account
#     can read it (intended, agents run the hooks). The runner restricts it to the queue;
#   - the runner's host key pinned in ~/.ssh/known_hosts. It is a parameter, read on the runner
#     by the operator, never fetched with ssh-keyscan: a hook cannot confirm a fingerprint;
#   - the SSH alias runq-runner (~/.ssh/config.d/runq.conf);
#   - runq-remote and spillway-settings in ~/.local/bin, and SPILLWAY_RUNQ_HOST=runq-runner in
#     ~/.config/runq/config.
#
# Prints the public key on stdout: adding it on the runner is the only step left. Idempotent.
#
# Run as the agent user, through `spillway-env setup` or alone:
#   SPILLWAY_RUNQ_RUNNER_HOST=runner-1.example.com SPILLWAY_RUNQ_RUNNER_USER=runner \
#   SPILLWAY_RUNQ_RUNNER_HOSTKEY="ssh-ed25519 AAAA..." bash runq-client-setup.sh
# SPILLWAY_RUNQ_RUNNER_HOSTKEY is the content of /etc/ssh/ssh_host_ed25519_key.pub on the runner.
set -euo pipefail

# Settings helper: next to this script when it was copied alone, else in the repo or installed.
for SETTINGS_LIB in "$(dirname "${BASH_SOURCE[0]}")"/{.,../bin}/spillway-settings.sh /usr/local/bin/spillway-settings; do
  [[ ! -r "$SETTINGS_LIB" ]] || break
done
# shellcheck source=../bin/spillway-settings.sh
. "$SETTINGS_LIB" || { echo "ERROR: copy bin/spillway-settings.sh next to this script" >&2; exit 1; }
adopt_former SPILLWAY_RUNQ_RUNNER_HOST SPILLWAY_RUNQ_RUNNER_USER SPILLWAY_RUNQ_RUNNER_HOSTKEY

RUNQ_ALIAS=runq-runner
KEY="$HOME/.ssh/runq_ed25519"
SSH_CONFIG="$HOME/.ssh/config"
SSH_CONF_DIR="$HOME/.ssh/config.d"
KNOWN_HOSTS="$HOME/.ssh/known_hosts"
CLIENT_CONFIG="$HOME/.config/runq/config"
BIN_DIR="$HOME/.local/bin"
# Same relative place in the repo (agent/) and once installed (/usr/local/lib/spillway/setup/).
RUNQ_REMOTE_SRC="$(dirname "${BASH_SOURCE[0]}")/../runq/client/runq-remote"

log() { printf '[runq-client-setup] %s\n' "$*" >&2; }
die() { printf '[runq-client-setup] ERROR: %s\n' "$*" >&2; exit 1; }

# --- Pure helpers (unit-tested in tests/runq-client-setup.bats) ------------

# valid_host <address> -> 0 for a DNS name, an IPv4 or an IPv6 address
valid_host() {
  [[ "$1" =~ ^[A-Za-z0-9]([A-Za-z0-9.-]*[A-Za-z0-9])?$ || "$1" =~ ^[0-9A-Fa-f:]*:[0-9A-Fa-f:]*$ ]]
}

# valid_user <name> -> 0 for an account name
valid_user() { [[ "$1" =~ ^[A-Za-z_][A-Za-z0-9_.-]*$ ]]; }

# host_key <public key line> -> "ssh-ed25519 <base64>" without the comment, 1 if not ed25519
host_key() {
  local type blob _
  [[ "$1" != *$'\n'* ]] || return 1
  read -r type blob _ <<< "$1"
  [[ "$type" == ssh-ed25519 && "$blob" =~ ^AAAAC3NzaC1lZDI1NTE5AAAAI[A-Za-z0-9+/]{43}$ ]] || return 1
  printf '%s %s\n' "$type" "$blob"
}

# ssh_alias <address> <account> -> content of the alias file
ssh_alias() {
  cat <<CONF
# Managed by runq-client-setup.sh - do not edit by hand.
Host $RUNQ_ALIAS
    HostName $1
    User $2
    IdentityFile $KEY
    IdentitiesOnly yes
    UserKnownHostsFile $KNOWN_HOSTS
    StrictHostKeyChecking yes
    HostKeyAlgorithms ssh-ed25519
CONF
}

# A line of the client config that sets the runner, under its current or former name
HOST_LINE='^[[:space:]]*(export[[:space:]]+)?(SPILLWAY_)?RUNQ_HOST='

# client_config <file> -> its content with SPILLWAY_RUNQ_HOST set to the alias, other settings kept
client_config() {
  if [[ -f "$1" ]]; then
    { grep -vE "$HOST_LINE" "$1" || true; }
  else
    echo "# Settings of runq-remote (shell assignments), see specs/spec-runq.md."
  fi
  echo "SPILLWAY_RUNQ_HOST=$RUNQ_ALIAS"
}

# --- Side effects ----------------------------------------------------------

# write_file <path> <content> <mode>: atomic; an identical file is not touched
write_file() {
  local tmp
  if [[ -f "$1" && "$(cat "$1")" == "$2" ]]; then
    [[ "$(stat -c %a "$1")" == "$3" ]] || chmod "$3" "$1"
    return 0
  fi
  tmp=$(mktemp "$1.tmp.XXXXXX")
  printf '%s\n' "$2" > "$tmp"
  chmod "$3" "$tmp"
  mv "$tmp" "$1"
  log "written: $1"
}

install_tool() { # <source> <target>; an identical file is not touched
  cmp -s "$1" "$2" && return 0
  install -m 755 "$1" "$2"
  log "installed: $2"
}

# pinned_keys <address> -> ed25519 keys known_hosts holds for it (hashed names included)
pinned_keys() {
  [[ -f "$KNOWN_HOSTS" ]] || return 0
  { ssh-keygen -F "$1" -f "$KNOWN_HOSTS" 2>/dev/null || true; } \
    | awk '$1 !~ /^[#@]/ && $2 == "ssh-ed25519" { print $2, $3 }' | sort -u
}

ensure_key() {
  if [[ ! -e "$KEY" ]]; then
    ssh-keygen -q -t ed25519 -N '' -C "runq $(id -un)@$(hostname)" -f "$KEY"
    log "key created: $KEY"
  fi
  local pub
  pub=$(ssh-keygen -y -P '' -f "$KEY" 2>/dev/null) \
    || die "$KEY is unreadable or has a passphrase; hooks cannot use it. Move it aside and re-run"
  [[ -f "$KEY.pub" ]] || write_file "$KEY.pub" "$pub" 644
}

# A non-interactive shell (ssh <environment> <command>) only reads ~/.bashrc, and Debian's
# returns early there: the line must come first.
ensure_path() {
  local rc="$HOME/.bashrc" content=""
  # shellcheck disable=SC2016
  if env -i HOME="$HOME" PATH=/usr/bin:/bin bash -c \
    '. "$HOME/.bashrc"; case ":$PATH:" in *":$1:"*) ;; *) exit 1 ;; esac' _ "$BIN_DIR" </dev/null &>/dev/null
  then return 0; fi
  [[ ! -f "$rc" ]] || content=$(cat "$rc")
  # shellcheck disable=SC2016
  write_file "$rc" "$(printf '%s\n%s' 'export PATH="$HOME/.local/bin:$PATH"  # added by runq-client-setup.sh' "$content")" \
    "$(stat -c %a "$rc" 2>/dev/null || echo 644)"
}

main() {
  # SPILLWAY_ALLOW_ROOT=1 only for the test suite (throwaway HOME, CI running as root).
  [[ $EUID -ne 0 || "${SPILLWAY_ALLOW_ROOT:-}" == 1 ]] || die "run as the agent user, not root"
  local host=${SPILLWAY_RUNQ_RUNNER_HOST:-} user=${SPILLWAY_RUNQ_RUNNER_USER:-} pin known include effective

  # Everything is checked before the first change.
  [[ -n "$host" ]] || die "set SPILLWAY_RUNQ_RUNNER_HOST to the address of the runner"
  [[ -n "$user" ]] || die "set SPILLWAY_RUNQ_RUNNER_USER to the work account of the runner"
  valid_host "$host" || die "invalid SPILLWAY_RUNQ_RUNNER_HOST: $host"
  valid_user "$user" || die "invalid SPILLWAY_RUNQ_RUNNER_USER: $user"
  pin=$(host_key "${SPILLWAY_RUNQ_RUNNER_HOSTKEY:-}") \
    || die "set SPILLWAY_RUNQ_RUNNER_HOSTKEY to the content of /etc/ssh/ssh_host_ed25519_key.pub, read on the runner"
  [[ -r "$RUNQ_REMOTE_SRC" ]] || die "$RUNQ_REMOTE_SRC missing: the operator must run spillway-update"
  host=${host,,}   # ssh looks names up in lower case
  known=$(pinned_keys "$host")
  # Never replaced silently: a different key is a reinstalled runner or an interception.
  [[ -z "$known" || "$known" == "$pin" ]] \
    || die "$KNOWN_HOSTS already holds another ed25519 key for $host. If the runner's key did change: ssh-keygen -R $host, then re-run"

  umask 077
  mkdir -p "$SSH_CONF_DIR" "$(dirname "$CLIENT_CONFIG")" "$BIN_DIR"
  chmod 700 "$HOME/.ssh" "$SSH_CONF_DIR"
  ensure_key

  if [[ -z "$known" ]]; then
    # A last line without a newline would swallow the new entry.
    if [[ -s "$KNOWN_HOSTS" && -n "$(tail -c1 "$KNOWN_HOSTS")" ]]; then echo >> "$KNOWN_HOSTS"; fi
    printf '%s %s\n' "$host" "$pin" >> "$KNOWN_HOSTS"
    log "host key pinned for $host"
  fi

  write_file "$SSH_CONF_DIR/runq.conf" "$(ssh_alias "$host" "$user")" 600
  # Same line as repo-add. It must come first in ~/.ssh/config to apply to every host.
  include="Include $SSH_CONF_DIR/*.conf"
  if ! grep -qxF "$include" "$SSH_CONFIG" 2>/dev/null; then
    write_file "$SSH_CONFIG" "$include$([[ ! -s "$SSH_CONFIG" ]] || printf '\n%s' "$(cat "$SSH_CONFIG")")" 600
  fi
  # What ssh really uses: an earlier block of ~/.ssh/config may win over the alias.
  effective=$(ssh -T -F "$SSH_CONFIG" -G "$RUNQ_ALIAS") || die "$SSH_CONFIG is not valid"
  local line
  for line in "hostname $host" "user $user" "identityfile $KEY" "stricthostkeychecking true"; do
    grep -qxF "$line" <<< "$effective" \
      || die "$SSH_CONFIG overrides the alias $RUNQ_ALIAS (expected '$line'): move '$include' to its first line"
  done

  install_tool "$SETTINGS_LIB" "$BIN_DIR/spillway-settings"   # first: runq-remote reads it
  install_tool "$RUNQ_REMOTE_SRC" "$BIN_DIR/runq-remote"
  ensure_path
  if ! grep -qxF "SPILLWAY_RUNQ_HOST=$RUNQ_ALIAS" "$CLIENT_CONFIG" 2>/dev/null \
    || [[ $(grep -cE "$HOST_LINE" "$CLIENT_CONFIG") -ne 1 ]]; then
    write_file "$CLIENT_CONFIG" "$(client_config "$CLIENT_CONFIG")" 600
  fi

  log "done. Add this public key on the runner, restricted to the run queue (specs/spec-runq.md, Security):"
  cat "$KEY.pub"
}

if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then main "$@"; fi
