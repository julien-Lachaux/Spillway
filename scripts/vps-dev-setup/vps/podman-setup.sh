#!/usr/bin/env bash
# Phase 3 of the Spillway VPS setup (Debian 13): rootless Podman, subordinate
# UID/GID ranges and swap, for each account whose role needs it (SPILLWAY_ROLES of
# /etc/spillway/environment.conf): the agent user (dev) and the runner account (runner).
#
# Requires bootstrap.sh to have run (agent user, linger, cgroup delegation).
# Run as root (ssh dev-server-1-operator, then /bin/su -). Idempotent.
set -euo pipefail
# Never trust the caller's PATH: a plain `su` keeps the agent user's PATH,
# which would let agent-controlled directories shadow system binaries.
export PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin

# Settings helper: next to this script when it was copied alone, else in the repo or installed.
for SETTINGS_LIB in "$(dirname "${BASH_SOURCE[0]}")"/{.,../bin}/spillway-settings.sh /usr/local/bin/spillway-settings; do
  [[ ! -r "$SETTINGS_LIB" ]] || break
done
# shellcheck source=../bin/spillway-settings.sh
. "$SETTINGS_LIB" || { echo "ERROR: copy bin/spillway-settings.sh next to this script" >&2; exit 1; }
adopt_former SPILLWAY_AGENT_USER SPILLWAY_SWAP_SIZE_GB SPILLWAY_SWAP_FILE

AGENT_USER="${SPILLWAY_AGENT_USER:-spillway-agent}"
CONF=/etc/spillway/environment.conf
SPILLWAY_SWAP_SIZE_GB="${SPILLWAY_SWAP_SIZE_GB:-4}"
SPILLWAY_SWAP_FILE="${SPILLWAY_SWAP_FILE:-/swapfile}"
SUBID_COUNT=65536

log() { printf '\n==> %s\n' "$*"; }
die() { printf 'ERROR: %s\n' "$*" >&2; exit 1; }

# podman_accounts <environment.conf> -> the accounts to prepare, one per line. A file without
# roles is that of a dev environment.
podman_accounts() {
  local roles runner
  roles=$(conf_raw "$1" SPILLWAY_ROLES)
  # spillway-env accepts spaces around a name.
  roles=${roles//[[:space:]\"]/}
  [[ ",${roles:-dev}," != *,dev,* ]] || printf '%s\n' "$AGENT_USER"
  [[ ",$roles," == *,runner,* ]] || return 0
  runner=$(conf_get "$1" SPILLWAY_RUNNER_USER)
  # Declared without its account: bootstrap.sh installs the queue and creates it.
  [[ -n "$runner" ]] || { echo "the runner role is declared but not installed: run bootstrap.sh first" >&2; return 1; }
  printf '%s\n' "$runner"
}

# --- What runs as the account (tested in tests/podman-setup.bats) ----------

# printable: stdin to stdout without the control characters a terminal would act on (C0 but
# tab and newline, DEL, C1). Unbuffered, so a prompt shows. It outlives a Ctrl-C to print the end.
# With --watch, the first line is a process id: once that process is over, what is already there is
# printed and the reading stops, even if something it left behind still holds the pipe.
printable() {
  perl -e '$SIG{INT} = $SIG{TERM} = $SIG{HUP} = "IGNORE"; $| = 1; my ($held, $watch, $end) = ("", "", 0);
    if (@ARGV) { while (sysread(STDIN, my $c, 1)) { last if $c eq "\n"; $watch .= $c } }
    while (1) {
      if ($watch && !$end) {
        my $stat = "";
        if (open(my $f, "<", "/proc/$watch/stat")) { $stat = <$f> // "" }
        $end = time + 2 if $stat !~ /\) [^ZX]/;
      }
      my $ready = "";
      vec($ready, 0, 1) = 1;
      if (select($ready, undef, undef, $watch ? 0.2 : undef) <= 0) { last if $end; next }
      last unless sysread(STDIN, my $in, 4096);
      local $_ = $held . $in;
      tr/\x00-\x08\x0b-\x1f\x7f//d;
      1 while s/\xc2[\x80-\x9f]//g;
      $held = s/\xc2\z// ? "\xc2" : "";
      print;
      last if $end && time >= $end;
    }' -- "$@"
}

# detached <command>...: run it in a session of its own, so that nothing it starts can open
# this terminal, with its output filtered. It keeps the caller's stdin; signals are passed on.
# It returns when the command does: what the command left running is not waited for, nor stopped.
detached() {
  {
    {
      printf '%s\n' "$BASHPID"
      setsid "$@" <&3 3<&- 2>&1 &
      local pid=$! status=0
      trap 'kill -TERM -- "-$pid" 2>/dev/null' INT TERM HUP
      wait "$pid" || status=$?
      # A signal ends wait early: wait again for the real end.
      while kill -0 "$pid" 2>/dev/null; do status=0; wait "$pid" || status=$?; done
      exit "$status"
    } 3<&0
  } | printable --watch
}

# as_agent <command>...: run it as AGENT_USER (with AGENT_HOME, AGENT_UID) through its systemd
# user session, with a clean environment, no input and no terminal.
as_agent() {
  # Subshell: run from the agent's home, root's cwd is not readable by it.
  ( cd "$AGENT_HOME" && detached runuser -u "$AGENT_USER" -- env -i \
      XDG_RUNTIME_DIR="/run/user/$AGENT_UID" \
      DBUS_SESSION_BUS_ADDRESS="unix:path=/run/user/$AGENT_UID/bus" \
      HOME="$AGENT_HOME" \
      PATH=/usr/local/bin:/usr/bin:/bin \
      "$@" </dev/null )
}

# Sourced by the tests: stop here, only the helpers are wanted.
if [[ "${BASH_SOURCE[0]}" != "$0" ]]; then return 0; fi

# --- Preconditions ---------------------------------------------------------
[[ $EUID -eq 0 ]] || die "run as root"
accounts=$(podman_accounts "$CONF") || die "nothing changed"
[[ -n "$accounts" ]] || die "no role of this environment runs containers"
for account in $accounts; do
  id "$account" &>/dev/null || die "user $account missing, run bootstrap.sh first"
done
[[ -f /etc/systemd/system/user@.service.d/delegate.conf ]] || die "cgroup delegation missing, run bootstrap.sh first"
[[ "$(stat -fc %T /sys/fs/cgroup)" == "cgroup2fs" ]] || die "cgroup v2 required"

# --- Packages --------------------------------------------------------------
# passt provides pasta (default rootless network in Podman 5), catatonit the
# pause process for pods, uidmap the newuidmap/newgidmap helpers.
log "Packages"
export DEBIAN_FRONTEND=noninteractive
apt-get update -q
apt-get -y -q install podman passt uidmap catatonit dbus-user-session
podman --version

# --- Subordinate UID/GID ranges --------------------------------------------
# Containers map their users onto this range: root in a container is an
# unprivileged UID on the host.
log "Subordinate ID ranges"
next_free_start() { # file
  awk -F: 'BEGIN { max = 99999 } { end = $2 + $3 - 1; if (end > max) max = end } END { print max + 1 }' "$1"
}
touch /etc/subuid /etc/subgid
for account in $accounts; do
  if ! grep -q "^$account:" /etc/subuid; then
    start="$(next_free_start /etc/subuid)"
    usermod --add-subuids "$start-$((start + SUBID_COUNT - 1))" "$account"
  fi
  if ! grep -q "^$account:" /etc/subgid; then
    start="$(next_free_start /etc/subgid)"
    usermod --add-subgids "$start-$((start + SUBID_COUNT - 1))" "$account"
  fi
  grep "^$account:" /etc/subuid /etc/subgid
done

# --- Swap ------------------------------------------------------------------
log "Swap (${SPILLWAY_SWAP_SIZE_GB}G at $SPILLWAY_SWAP_FILE)"
swap_total_kb() { awk 'NR > 1 { total += $3 } END { print total + 0 }' /proc/swaps; }
wanted_kb=$((SPILLWAY_SWAP_SIZE_GB * 1024 * 1024 - 1024))   # small tolerance for the swap header

if (( $(swap_total_kb) >= wanted_kb )); then
  echo "Enough swap already active, leaving it as is."
  # Make sure our swap file, if it is the active one, survives a reboot.
  if swapon --show=NAME --noheadings | grep -qx "$SPILLWAY_SWAP_FILE"; then
    grep -q "^$SPILLWAY_SWAP_FILE " /etc/fstab || echo "$SPILLWAY_SWAP_FILE none swap sw 0 0" >> /etc/fstab
  fi
else
  if swapon --show=NAME --noheadings | grep -qx "$SPILLWAY_SWAP_FILE"; then
    swapoff "$SPILLWAY_SWAP_FILE"   # active but too small: recreate it
    rm -f "$SPILLWAY_SWAP_FILE"
  elif [[ -e "$SPILLWAY_SWAP_FILE" ]]; then
    # Leftover file (provider image or interrupted run): reuse it only if it is
    # a valid swap area of the right size, otherwise recreate it.
    size_kb=$(( $(stat -c %s "$SPILLWAY_SWAP_FILE") / 1024 ))
    if [[ "$(blkid -p -s TYPE -o value "$SPILLWAY_SWAP_FILE" 2>/dev/null)" != "swap" ]] || (( size_kb < wanted_kb )); then
      rm -f "$SPILLWAY_SWAP_FILE"
    fi
  fi
  if [[ ! -e "$SPILLWAY_SWAP_FILE" ]]; then
    fallocate -l "${SPILLWAY_SWAP_SIZE_GB}G" "$SPILLWAY_SWAP_FILE" \
      || dd if=/dev/zero of="$SPILLWAY_SWAP_FILE" bs=1M count=$((SPILLWAY_SWAP_SIZE_GB * 1024)) status=none
    chmod 600 "$SPILLWAY_SWAP_FILE"
    mkswap "$SPILLWAY_SWAP_FILE" >/dev/null
  fi
  chmod 600 "$SPILLWAY_SWAP_FILE"
  swapon "$SPILLWAY_SWAP_FILE"
  grep -q "^$SPILLWAY_SWAP_FILE " /etc/fstab || echo "$SPILLWAY_SWAP_FILE none swap sw 0 0" >> /etc/fstab
fi
# Swap is a safety net against OOM during builds, not extra working memory.
echo 'vm.swappiness = 10' > /etc/sysctl.d/60-spillway-swap.conf
sysctl -q --system
swapon --show

# --- Podman state of each account ------------------------------------------
# Run as the account with its own systemd user session (linger keeps it alive).
prepare_account() { # sets AGENT_USER, AGENT_HOME and AGENT_UID, which as_agent reads
  AGENT_USER=$1
  AGENT_UID="$(id -u "$AGENT_USER")"
  AGENT_HOME="$(getent passwd "$AGENT_USER" | cut -d: -f6)"
  log "Podman state of $AGENT_USER"
  loginctl enable-linger "$AGENT_USER"
  # The user manager must have a D-Bus session bus for Podman's systemd cgroup
  # manager. If it started before dbus-user-session was installed (it did: linger
  # was enabled by bootstrap.sh), restart it. This stops the account's user services.
  for _ in $(seq 1 5); do [[ -S "/run/user/$AGENT_UID/bus" ]] && break; sleep 1; done
  if [[ ! -S "/run/user/$AGENT_UID/bus" ]]; then
    echo "Restarting the user manager of $AGENT_USER to get a session bus."
    systemctl restart "user@$AGENT_UID.service"
    for _ in $(seq 1 10); do [[ -S "/run/user/$AGENT_UID/bus" ]] && break; sleep 1; done
  fi
  [[ -S "/run/user/$AGENT_UID/bus" ]] || die "no D-Bus session bus for $AGENT_USER (is dbus-user-session installed?)"
  # Picks up new subordinate ranges for any existing storage.
  as_agent podman system migrate
  as_agent podman info --format \
    'rootless={{.Host.Security.Rootless}} cgroup={{.Host.CgroupsVersion}} manager={{.Host.CgroupManager}} network={{.Host.NetworkBackend}}'
}
for account in $accounts; do prepare_account "$account"; done

log "Done. For a dev environment, run verify-podman.sh from your machine."
