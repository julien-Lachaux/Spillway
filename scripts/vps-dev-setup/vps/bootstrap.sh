#!/usr/bin/env bash
# Bootstrap a Spillway VPS (Debian 13): users, SSH hardening, firewall, Tailscale.
#
# Two SSH users, both key-only, Tailnet-only and without sudo; root SSH login is disabled:
#   - AGENT_USER, for agents and the Spillway client: forwarding is local only, to services on
#     the machine itself (no remote, agent or X11 forwarding); it cannot become root;
#   - OPERATOR_USER, for the human operator: no forwarding; the only user that may use su
#     (pam_wheel, root password required) and the only polkit administrator.
# Authorized keys live in /etc/ssh/authorized_keys/<user>, owned by root, so a user cannot add
# its own keys; the operator's file is readable by the operator only.
# On a machine where AGENT_USER still has su (bootstrapped before the operator account), su is
# left as it is: migration 0005 removes it, once the new account is proven to work.
#
# Also creates the environment's settings file, /etc/spillway/environment.conf (root-owned,
# world-readable), from SPILLWAY_ENV_NAME, SPILLWAY_DEV_DOMAIN and SPILLWAY_OPERATOR (required).
# An existing file is never rewritten: edit it by hand, as root.
#
# Run as root and keep that session open until verify-access.sh passes.
# Idempotent: re-run with SPILLWAY_ALLOW_PUBLIC_SSH=no once access over Tailscale works.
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
adopt_former SPILLWAY_AGENT_USER SPILLWAY_PUBKEY_FILE SPILLWAY_ENV_NAME SPILLWAY_DEV_DOMAIN \
  SPILLWAY_ALLOW_PUBLIC_SSH SPILLWAY_TS_HOSTNAME SPILLWAY_TS_TAG \
  SPILLWAY_TS_AUTHKEY SPILLWAY_SU_GROUP

AGENT_USER="${SPILLWAY_AGENT_USER:-spillway-agent}"
OPERATOR_USER="${SPILLWAY_OPERATOR_USER:-spillway-operator}"
SPILLWAY_PUBKEY_FILE="${SPILLWAY_PUBKEY_FILE:?path to the public key(s) allowed to log in as the agent user}"
SPILLWAY_OPERATOR_PUBKEY_FILE="${SPILLWAY_OPERATOR_PUBKEY_FILE:-}"
SPILLWAY_ENV_NAME="${SPILLWAY_ENV_NAME:?set SPILLWAY_ENV_NAME to the name of this environment, e.g. dev-server-1}"
SPILLWAY_DEV_DOMAIN="${SPILLWAY_DEV_DOMAIN:?set SPILLWAY_DEV_DOMAIN to the dev domain, e.g. dev.example.com}"
SPILLWAY_OPERATOR="${SPILLWAY_OPERATOR:?set SPILLWAY_OPERATOR to the operator name, e.g. Jane Doe}"
SPILLWAY_MAX_WORKSPACES="${SPILLWAY_MAX_WORKSPACES:-4}"   # same value as DEFAULT_MAX_WORKSPACES in bin/spillway-env.sh
SPILLWAY_ALLOW_PUBLIC_SSH="${SPILLWAY_ALLOW_PUBLIC_SSH:-yes}"
SPILLWAY_TS_HOSTNAME="${SPILLWAY_TS_HOSTNAME:?set SPILLWAY_TS_HOSTNAME to the host name of this machine, also its name on the tailnet, e.g. dev-server-1}"
SPILLWAY_TS_TAG="${SPILLWAY_TS_TAG:-tag:spillway-env}"
SPILLWAY_TS_AUTHKEY="${SPILLWAY_TS_AUTHKEY:-}"
SPILLWAY_SU_GROUP="${SPILLWAY_SU_GROUP:-su-users}"

# Tailscale address ranges (IPv4 CGNAT range and Tailscale ULA prefix).
TAILNET_SOURCES="100.64.0.0/10,fd7a:115c:a1e0::/48"
KEYS_DIR="/etc/ssh/authorized_keys"
SPILLWAY_POLKIT_DIR=/etc/polkit-1/rules.d

log() { printf '\n==> %s\n' "$*"; }
die() { printf 'ERROR: %s\n' "$*" >&2; exit 1; }

# --- Settings file helpers (tested in tests/bootstrap.bats) ----------------

# validate_settings -> 0, or the first invalid value on stderr and 1
validate_settings() {
  local label='[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?'
  [[ "$SPILLWAY_ENV_NAME" =~ ^$label$ ]] \
    || { echo "invalid SPILLWAY_ENV_NAME (lowercase letters, digits and dashes, 63 at most): $SPILLWAY_ENV_NAME" >&2; return 1; }
  [[ "$SPILLWAY_DEV_DOMAIN" =~ ^$label(\.$label)+$ ]] || { echo "invalid SPILLWAY_DEV_DOMAIN: $SPILLWAY_DEV_DOMAIN" >&2; return 1; }
  [[ "$SPILLWAY_OPERATOR" =~ ^[^\<\>\"[:cntrl:]]+$ ]] || { echo "invalid SPILLWAY_OPERATOR" >&2; return 1; }
  [[ "$SPILLWAY_MAX_WORKSPACES" =~ ^[1-9][0-9]*$ ]] \
    || { echo "SPILLWAY_MAX_WORKSPACES must be a positive integer: $SPILLWAY_MAX_WORKSPACES" >&2; return 1; }
  [[ "$OPERATOR_USER" =~ ^[a-z_][a-z0-9_-]{0,30}$ && "$OPERATOR_USER" != root && "$OPERATOR_USER" != "$AGENT_USER" ]] \
    || { echo "invalid SPILLWAY_OPERATOR_USER (not root, not the agent user): $OPERATOR_USER" >&2; return 1; }
}

# --- Account helpers (tested in tests/bootstrap.bats) ----------------------

# separate_keys <agent-keys> <operator-keys> -> 0 when no key is in both files
separate_keys() {
  local blob='AAAA[A-Za-z0-9+/=]+'
  ! grep -oE "$blob" "$2" | grep -qxF -f <(grep -oE "$blob" "$1")
}

# authorized_keys <public-key-file> [<more options>] -> each key, limited to the Tailnet
authorized_keys() {
  local opts="from=\"$TAILNET_SOURCES\",no-agent-forwarding,no-X11-forwarding,no-user-rc${2:+,$2}"
  sed -e '/^[[:space:]]*$/d' -e '/^#/d' -e "s|^|$opts |" "$1"
}

# sshd_dropin -> content of the sshd drop-in. The Match block stays last.
sshd_dropin() {
  cat <<EOF
# Managed by spillway bootstrap.sh - do not edit by hand.
AuthorizedKeysFile $KEYS_DIR/%u
PermitRootLogin no
PasswordAuthentication no
KbdInteractiveAuthentication no
AuthenticationMethods publickey
AllowUsers $AGENT_USER $OPERATOR_USER
X11Forwarding no
AllowAgentForwarding no
# Local forwarding only, and only to services on the VPS itself: needed by
# VS Code Remote-SSH and OpenCode remote. Remote forwarding stays disabled, so
# the VPS can never open a tunnel back to the client, and the client cannot
# use the VPS as a relay to other hosts.
AllowTcpForwarding local
PermitOpen 127.0.0.1:* [::1]:* localhost:*
AllowStreamLocalForwarding no
PermitTunnel no
MaxAuthTries 3
LoginGraceTime 20
ClientAliveInterval 300
ClientAliveCountMax 2
Match User $OPERATOR_USER
    AllowTcpForwarding no
    PermitTunnel no
EOF
}

# polkit_rule -> polkit asks the password of an "administrator", root's when nobody is in the
# sudo group. The operator account has none, so run0 and systemctl cannot be used to become root.
polkit_rule() {
  printf '// Managed by Spillway.\npolkit.addAdminRule(function(action, subject) {\n    return ["unix-user:%s"];\n});\n' \
    "$OPERATOR_USER"
}

# recorded_operator <file> -> the operator account it names, empty when it names none or is missing
# (a new machine has no file yet: that is not a failure)
recorded_operator() { conf_get "$1" SPILLWAY_OPERATOR_USER || true; }

# set_su_members <group>: on a machine where the agent user still has su, only add the operator
# (the old way in is removed by migration 0005, after proof that the new one works). Otherwise
# the operator is the only member, and the only polkit administrator.
set_su_members() {
  if [[ " $(id -nG "$AGENT_USER") " == *" $1 "* ]]; then
    usermod -aG "$1" "$OPERATOR_USER"
    echo "$AGENT_USER still has su: run 'spillway-migrate apply' to leave it to $OPERATOR_USER only"
    return 0
  fi
  gpasswd -M "$OPERATOR_USER" "$1" >/dev/null
  [[ -d "$SPILLWAY_POLKIT_DIR" ]] || install -d -m 755 "$SPILLWAY_POLKIT_DIR"
  polkit_rule > "$SPILLWAY_POLKIT_DIR/00-spillway-admin.rules"
  chmod 644 "$SPILLWAY_POLKIT_DIR/00-spillway-admin.rules"
}

# environment_conf -> content of a new environment.conf
environment_conf() {
  local default_ceiling=4
  cat <<EOF
# Settings of this Spillway environment (the machine), read by spillway-env.
# Owned by root so agents can read it but not raise their own limits: edit it as root.
# One KEY=value per line, no quotes. No secret here: the file is world-readable.
SPILLWAY_ENV_NAME=$SPILLWAY_ENV_NAME
SPILLWAY_DEV_DOMAIN=$SPILLWAY_DEV_DOMAIN
SPILLWAY_OPERATOR=$SPILLWAY_OPERATOR
# Account of the human operator, the only one that can become root.
SPILLWAY_OPERATOR_USER=$OPERATOR_USER
# Simultaneous workspaces.
SPILLWAY_MAX_WORKSPACES=$SPILLWAY_MAX_WORKSPACES
# Limits given to the project hooks for each container of a workspace (same defaults as
# DEFAULT_CONTAINER_* in bin/spillway-env.sh).
SPILLWAY_WORKSPACE_CONTAINER_CPUS=1
SPILLWAY_WORKSPACE_CONTAINER_MEMORY=512m
SPILLWAY_WORKSPACE_CONTAINER_PIDS=256
# Not used by the Bash tooling, reserved for the Rust spillway-env: highest SPILLWAY_MAX_WORKSPACES
# a request may set, automatic updates (off, patch or minor), parallel runs and their ceiling.
SPILLWAY_MAX_WORKSPACES_CEILING=$(( SPILLWAY_MAX_WORKSPACES > default_ceiling ? SPILLWAY_MAX_WORKSPACES : default_ceiling ))
SPILLWAY_AUTO_UPDATE=patch
SPILLWAY_MAX_RUNS=1
SPILLWAY_MAX_RUNS_CEILING=4
EOF
}

# create_environment_conf <file>: create it (mode 644) only when missing; an existing file
# is left untouched. Written aside then moved: never seen half-written or with a looser mode.
create_environment_conf() {
  local tmp
  if [[ -e "$1" ]]; then
    echo "$1: already present, content kept"
    return 0
  fi
  tmp=$(mktemp "$1.tmp.XXXXXX")
  environment_conf > "$tmp"
  chmod 644 "$tmp"
  mv "$tmp" "$1"
  echo "$1: created"
}

# Sourced by the tests: stop here, only the helpers are wanted.
if [[ "${BASH_SOURCE[0]}" != "$0" ]]; then return 0; fi

# --- Preconditions ---------------------------------------------------------
[[ $EUID -eq 0 ]] || die "run as root"
# An account already recorded is kept unless another is asked for.
if [[ -z "${SPILLWAY_OPERATOR_USER:-}" ]]; then
  recorded=$(recorded_operator /etc/spillway/environment.conf)
  OPERATOR_USER=${recorded:-$OPERATOR_USER}
fi
validate_settings || die "invalid settings, nothing changed"
[[ "$SPILLWAY_ALLOW_PUBLIC_SSH" =~ ^(yes|no)$ ]] || die "SPILLWAY_ALLOW_PUBLIC_SSH must be yes or no"
. /etc/os-release
[[ "${VERSION_CODENAME:-}" == "trixie" ]] || die "expected Debian 13 (trixie), got ${PRETTY_NAME:-unknown}"
[[ -r "$SPILLWAY_PUBKEY_FILE" ]] || die "cannot read $SPILLWAY_PUBKEY_FILE"
ssh-keygen -l -f "$SPILLWAY_PUBKEY_FILE" >/dev/null || die "invalid public key file: $SPILLWAY_PUBKEY_FILE"
[[ -r "$SPILLWAY_OPERATOR_PUBKEY_FILE" ]] \
  || die "set SPILLWAY_OPERATOR_PUBKEY_FILE to the operator's public key: a key of its own, with a passphrase"
ssh-keygen -l -f "$SPILLWAY_OPERATOR_PUBKEY_FILE" >/dev/null || die "invalid public key file: $SPILLWAY_OPERATOR_PUBKEY_FILE"
separate_keys "$SPILLWAY_PUBKEY_FILE" "$SPILLWAY_OPERATOR_PUBKEY_FILE" \
  || die "the operator and the agent user need different keys: agents may run where the agent key is"

# --- Packages and automatic security updates -------------------------------
log "Packages"
export DEBIAN_FRONTEND=noninteractive
apt-get update -q
apt-get -y -q full-upgrade
apt-get -y -q install nftables unattended-upgrades apt-listchanges \
  curl ca-certificates gnupg systemd-container

cat > /etc/apt/apt.conf.d/20auto-upgrades <<'EOF'
APT::Periodic::Update-Package-Lists "1";
APT::Periodic::Unattended-Upgrade "1";
EOF

# --- Root: password for su, never reachable over SSH -----------------------
# The provider's initial root password was sent by e-mail: replace it once.
log "Root"
# Traversable by the agent, which reads environment.conf and layout-version; root-owned,
# so it cannot change them. The marker below stays private.
install -d -m 755 -o root -g root /etc/spillway
if [[ ! -e /etc/spillway/root-password-rotated ]]; then
  echo "Set a new strong, unique root password (used with '/bin/su -' on the box):"
  passwd root
  touch /etc/spillway/root-password-rotated
fi
# Outside the block: machines bootstrapped earlier converge too.
chown root:root /etc/spillway/root-password-rotated
chmod 600 /etc/spillway/root-password-rotated

# --- Settings of the environment -------------------------------------------
log "Settings (/etc/spillway/environment.conf)"
create_environment_conf /etc/spillway/environment.conf
chown root:root /etc/spillway/environment.conf
chmod 644 /etc/spillway/environment.conf

# --- Users ------------------------------------------------------------------
log "Users $AGENT_USER and $OPERATOR_USER"
for u in "$AGENT_USER" "$OPERATOR_USER"; do
  id "$u" &>/dev/null || useradd --create-home --user-group --shell /bin/bash "$u"
  chmod 700 "$(getent passwd "$u" | cut -d: -f6)"
  for g in sudo adm systemd-journal; do gpasswd -d "$u" "$g" &>/dev/null || true; done
  usermod -p '*' "$u"   # no valid password: SSH key only
done
# No group in common: neither account reaches the other's files.
gpasswd -d "$AGENT_USER" "$(id -gn "$OPERATOR_USER")" &>/dev/null || true
gpasswd -d "$OPERATOR_USER" "$(id -gn "$AGENT_USER")" &>/dev/null || true

# Restrict su to members of SPILLWAY_SU_GROUP (the agent user and service users are locked out).
groupadd -f "$SPILLWAY_SU_GROUP"
if ! grep -qE "^auth\s+required\s+pam_wheel\.so.*group=$SPILLWAY_SU_GROUP" /etc/pam.d/su; then
  sed -i "/^auth\s\+sufficient\s\+pam_rootok\.so/a auth       required   pam_wheel.so use_uid group=$SPILLWAY_SU_GROUP" /etc/pam.d/su
fi
grep -qE "^auth\s+required\s+pam_wheel\.so.*group=$SPILLWAY_SU_GROUP" /etc/pam.d/su || die "failed to configure pam_wheel"
set_su_members "$SPILLWAY_SU_GROUP"

# Processes of the same user cannot attach to an interactive su session.
echo 'kernel.yama.ptrace_scope = 1' > /etc/sysctl.d/60-spillway-ptrace.conf
sysctl -q --system

# --- Authorized keys (root-owned, Tailnet-only) ----------------------------
log "Authorized keys"
install -d -m 755 -o root -g root "$KEYS_DIR"
install_keys() { # <user> <group> <mode> <public-key-file> [<more options>]
  authorized_keys "$4" "${5:-}" > "$KEYS_DIR/$1.tmp"
  chown "root:$2" "$KEYS_DIR/$1.tmp"
  chmod "$3" "$KEYS_DIR/$1.tmp"
  mv "$KEYS_DIR/$1.tmp" "$KEYS_DIR/$1"
}
install_keys "$AGENT_USER" root 644 "$SPILLWAY_PUBKEY_FILE"
# Readable by sshd running as the operator, by nobody else.
install_keys "$OPERATOR_USER" "$(id -gn "$OPERATOR_USER")" 640 "$SPILLWAY_OPERATOR_PUBKEY_FILE" no-port-forwarding

# --- Tailscale (before sshd hardening: the key only works over the Tailnet) -
log "Tailscale"
if ! command -v tailscale >/dev/null; then
  curl -fsSL https://pkgs.tailscale.com/stable/debian/trixie.noarmor.gpg \
    -o /usr/share/keyrings/tailscale-archive-keyring.gpg
  curl -fsSL https://pkgs.tailscale.com/stable/debian/trixie.tailscale-keyring.list \
    -o /etc/apt/sources.list.d/tailscale.list
  apt-get update -q
  apt-get -y -q install tailscale
fi
systemctl enable --now tailscaled
if ! tailscale status &>/dev/null; then
  ts_args=(--hostname="$SPILLWAY_TS_HOSTNAME" --advertise-tags="$SPILLWAY_TS_TAG" --ssh=false)
  [[ -n "$SPILLWAY_TS_AUTHKEY" ]] && ts_args+=(--authkey="$SPILLWAY_TS_AUTHKEY")
  tailscale up "${ts_args[@]}"
fi
tailscale ip -4 >/dev/null || die "Tailscale is not connected, stopping before sshd hardening"
# Keep the Tailscale name and the system hostname aligned (also fixes earlier runs).
tailscale set --hostname="$SPILLWAY_TS_HOSTNAME"
hostnamectl set-hostname "$SPILLWAY_TS_HOSTNAME"
if grep -q '^127\.0\.1\.1' /etc/hosts; then
  sed -i "s/^127\.0\.1\.1.*/127.0.1.1\t$SPILLWAY_TS_HOSTNAME/" /etc/hosts
else
  printf '127.0.1.1\t%s\n' "$SPILLWAY_TS_HOSTNAME" >> /etc/hosts
fi

# --- Firewall --------------------------------------------------------------
# Own table only, no "flush ruleset": that would wipe Tailscale's rules on reload.
log "Firewall (public SSH: $SPILLWAY_ALLOW_PUBLIC_SSH)"
public_ssh_rule=""
if [[ "$SPILLWAY_ALLOW_PUBLIC_SSH" == "yes" ]]; then
  public_ssh_rule='tcp dport 22 accept comment "temporary: bootstrap only"'
fi
cat > /etc/nftables.conf <<EOF
#!/usr/sbin/nft -f
# Managed by spillway bootstrap.sh - do not edit by hand.
table inet spillway
delete table inet spillway
table inet spillway {
  chain input {
    type filter hook input priority filter; policy drop;
    ct state established,related accept
    ct state invalid drop
    iif "lo" accept
    meta l4proto { icmp, ipv6-icmp } accept
    iifname "tailscale0" tcp dport { 22, 443, 8443 } accept comment "SSH, HTTPS (redirected to 8443)"
    udp dport 41641 accept comment "tailscale direct connections"
    ip6 saddr fe80::/10 udp dport 546 accept comment "DHCPv6 replies"
    $public_ssh_rule
  }
  chain forward {
    type filter hook forward priority filter; policy drop;
  }
  # Rootless Traefik listens on 8443: expose it as 443 on the Tailnet only,
  # without lowering net.ipv4.ip_unprivileged_port_start for every process.
  chain prerouting {
    type nat hook prerouting priority dstnat; policy accept;
    iifname "tailscale0" tcp dport 443 redirect to :8443
  }
  # Same redirect for requests made from the VPS itself (e2e tests, agents).
  chain output {
    type nat hook output priority dstnat; policy accept;
    fib daddr type local tcp dport 443 redirect to :8443
  }
}
EOF
nft -c -f /etc/nftables.conf || die "nftables config invalid"
# Debian's unit runs "nft flush ruleset" on stop/restart, which would also
# wipe Tailscale's rules: only remove our own table instead.
install -d /etc/systemd/system/nftables.service.d
cat > /etc/systemd/system/nftables.service.d/spillway.conf <<'EOF'
[Service]
ExecStop=
ExecStop=-/usr/sbin/nft delete table inet spillway
EOF
systemctl daemon-reload
systemctl enable nftables
nft -f /etc/nftables.conf

# --- sshd (last: the current root session survives the reload) -------------
# Drop-ins are read first and the first value wins, so this file overrides
# sshd_config and any later drop-in (e.g. 50-cloud-init.conf).
log "sshd"
sshd_dropin > /etc/ssh/sshd_config.d/10-spillway.conf
sshd -t || die "sshd config invalid, not reloading"
systemctl reload-or-restart ssh   # existing sessions survive both

# --- Agent runtime: cgroup delegation, then lingering (rootless Podman) -----
# Delegation must exist before the user manager starts, hence before linger.
log "Agent runtime"
install -d /etc/systemd/system/user@.service.d
cat > /etc/systemd/system/user@.service.d/delegate.conf <<'EOF'
[Service]
Delegate=cpu cpuset io memory pids
EOF
systemctl daemon-reload
loginctl enable-linger "$AGENT_USER"

log "Done. Tailscale IP: $(tailscale ip -4)"
echo "Keep this root session open. From your machine: log in as $OPERATOR_USER, check that su - works,"
echo "and run verify-access.sh."
if [[ -e /var/run/reboot-required ]]; then
  echo "A reboot is required (kernel or core library update): reboot, then re-run verify-access.sh."
fi
if [[ "$SPILLWAY_ALLOW_PUBLIC_SSH" == "yes" ]]; then
  echo "Public SSH is still open. Once verified, and the provider console tested,"
  echo "re-run with SPILLWAY_ALLOW_PUBLIC_SSH=no."
fi
