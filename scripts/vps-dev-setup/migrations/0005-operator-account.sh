#!/usr/bin/env bash
# run-as: root
# requires: useradd usermod groupadd gpasswd getent id sed grep ssh-keygen sshd systemctl
# 0005-operator-account: layout v4 -> v5. The human operator gets an account of their own
# (operator's decision, 2026-12-23), distinct from the agents' account: SSH by key over
# Tailscale, and the only account that can become root (su). The agents' account loses su. Root
# SSH login stays disabled.
#
# apply never removes a way in before the new one is proven:
#   1. creates the account, installs its key, lets it log in and use su (additive);
#   2. waits until the operator, in a second session, logs in with the new account, runs
#      "su -" and there runs "bash <this file> confirm";
#   3. only then leaves the new account alone in the su group, and makes polkit (run0,
#      systemctl) refuse the root password too.
# Aborted or interrupted, the machine keeps both ways and stays at layout v4: run apply again.
#
# confirm  run by the operator from the new account after "su -". It accepts only a root shell
#          whose login uid (/proc/self/loginuid, set at SSH login and kept by su) is the new
#          account's: a shell reached from the agents' account is refused.
# revert   gives the su path back to who had it and removes the polkit rule; the operator
#          account is kept. Layout back to v4.
#
# Frozen and self-contained: never edit once released (fix forward), and never call
# the current bin/ scripts (they change). Duplication is accepted.
set -euo pipefail

SPILLWAY_ETC="${SPILLWAY_ETC:-/etc/spillway}"
AGENT_USER="${SPILLWAY_AGENT_USER:-spillway-agent}"
# The paths below are only overridden by the tests.
KEYS_DIR="${SPILLWAY_KEYS_DIR:-/etc/ssh/authorized_keys}"
SSHD_DROPIN="${SPILLWAY_SSHD_DROPIN:-/etc/ssh/sshd_config.d/10-spillway.conf}"
PAM_DIR="${SPILLWAY_PAM_DIR:-/etc/pam.d}"
POLKIT_DIR="${SPILLWAY_POLKIT_DIR:-/etc/polkit-1/rules.d}"
LOGINUID_FILE="${SPILLWAY_LOGINUID_FILE:-/proc/self/loginuid}"

CONF_FILE="$SPILLWAY_ETC/environment.conf"
CONFIRMED="$SPILLWAY_ETC/operator-account-confirmed"
PREVIOUS="$SPILLWAY_ETC/operator-account-previous-su"
POLKIT_RULE="$POLKIT_DIR/00-spillway-admin.rules"
DEFAULT_OPERATOR_USER=spillway-operator

die() { printf 'ERROR: %s\n' "$*" >&2; exit 1; }

require_root() { [[ $EUID -eq 0 || "${SPILLWAY_TEST_MODE:-}" == 1 ]] || die "run as root"; }

configured_user() { sed -n 's/^SPILLWAY_OPERATOR_USER=//p' "$CONF_FILE" 2>/dev/null | tail -n1; }
operator_user() { local u; u=$(configured_user); printf '%s\n' "${u:-$DEFAULT_OPERATOR_USER}"; }

# The group pam_wheel restricts su to.
su_group() {
  sed -n 's/^auth[[:space:]]\+required[[:space:]]\+pam_wheel\.so.*group=\([a-z0-9_-]\+\).*/\1/p' \
    "$PAM_DIR/su" 2>/dev/null | head -n1
}
members() { getent group "$1" | cut -d: -f4 | tr ',' ' '; }
# others_in_su <operator> <group> -> the members of the su group who are not the operator
others_in_su() {
  local m
  for m in $(members "$2"); do [[ "$m" == "$1" ]] || printf '%s\n' "$m"; done
}

keys_of() { grep -oE 'AAAA[A-Za-z0-9+/=]+' "$1" 2>/dev/null || true; }

# check_identity <operator> -> dies unless this name can be the operator account
check_identity() {
  local op=$1 g
  [[ "$op" =~ ^[a-z_][a-z0-9_-]{0,30}$ ]] || die "invalid account name: $op"
  [[ "$op" != root && "$op" != "$AGENT_USER" ]] || die "the operator account cannot be $op"
  getent passwd "$op" >/dev/null || return 0
  (( $(id -u "$op") >= 1000 )) || die "$op is a system account"
  for g in $(id -nG "$op"); do
    case "$g" in sudo|adm|"$AGENT_USER") die "$op is in the group $g: remove it first" ;; esac
  done
  for g in $(id -nG "$AGENT_USER"); do
    [[ "$g" != "$op" ]] || die "$AGENT_USER is in the group $op: remove it first"
  done
}

no_sudo() { # <user>
  command -v sudo >/dev/null || return 0
  ! LC_ALL=C sudo -n -l -U "$1" 2>/dev/null | grep -q 'may run'
}

cmd_check() {
  local op group
  op=$(operator_user); group=$(su_group)
  [[ -n "$group" ]] || die "$PAM_DIR/su does not restrict su with pam_wheel: run bootstrap.sh first"
  grep -qE '^session[[:space:]]+[a-z]+[[:space:]]+pam_loginuid\.so' "$PAM_DIR/sshd" \
    || die "$PAM_DIR/sshd has no pam_loginuid: the confirmation could not be checked"
  grep -qE '^AllowUsers ' "$SSHD_DROPIN" || die "$SSHD_DROPIN is missing or has no AllowUsers: run bootstrap.sh first"
  getent passwd "$AGENT_USER" >/dev/null || die "no account $AGENT_USER"
  check_identity "$op"
  no_sudo "$AGENT_USER" || die "$AGENT_USER has sudo rules: remove them first"
  [[ "$(sed -n 's/^root:\([^:]*\):.*/\1/p' "${SPILLWAY_SHADOW:-/etc/shadow}")" == '$'* ]] \
    || die "root has no password: set one (passwd root), or su would be closed to everybody"
}

cmd_plan() {
  local op group
  op=$(operator_user); group=$(su_group)
  printf 'operator-account %s (asked on the terminal if you want another name)\n' "$op"
  printf 'ssh-key %s/%s (public key asked on the terminal, a key of its own)\n' "$KEYS_DIR" "$op"
  printf 'sshd allow %s, without forwarding\n' "$op"
  printf 'then WAIT for your confirmation from a second session, and only after it:\n'
  printf 'remove-su %s (members of %s now: %s)\n' "$AGENT_USER" "$group" "$(members "$group")"
  printf 'polkit-rule %s (no run0 or systemctl with the root password)\n' "$POLKIT_RULE"
}

set_conf_user() { # <operator>: recorded in environment.conf, for the tools and re-runs
  [[ "$(configured_user)" != "$1" ]] || return 0
  [[ -f "$CONF_FILE" ]] || return 0
  local tmp
  tmp=$(mktemp "$CONF_FILE.tmp.XXXXXX")
  { sed '/^SPILLWAY_OPERATOR_USER=/d' "$CONF_FILE"; printf 'SPILLWAY_OPERATOR_USER=%s\n' "$1"; } > "$tmp"
  chmod 644 "$tmp"
  mv -f "$tmp" "$CONF_FILE"
}

install_key() { # <operator>: asks for the public key unless one is already installed
  local op=$1 file="$KEYS_DIR/$1" key tmp blob
  if [[ ! -s "$file" ]]; then
    printf 'On your workstation: a NEW key, with a passphrase, for this account only:\n'
    printf '  ssh-keygen -t ed25519 -f ~/.ssh/spillway_operator\n'
    read -r -p 'Paste the content of ~/.ssh/spillway_operator.pub: ' key || die "no key given"
    [[ "$key" =~ ^(ssh-ed25519|ssh-rsa|ecdsa-sha2-[a-z0-9-]+|sk-[a-z0-9@.-]+)\ AAAA ]] || die "not a public key line"
    tmp=$(mktemp "$KEYS_DIR/.$op.XXXXXX")
    printf '%s\n' "$key" > "$tmp"
    ssh-keygen -l -f "$tmp" >/dev/null || { rm -f "$tmp"; die "invalid public key"; }
    blob=$(keys_of "$tmp")
    if keys_of "$KEYS_DIR/$AGENT_USER" | grep -qxF "$blob"; then
      rm -f "$tmp"; die "this key already opens $AGENT_USER: use a separate key"
    fi
    printf 'from="100.64.0.0/10,fd7a:115c:a1e0::/48",no-agent-forwarding,no-port-forwarding,no-X11-forwarding,no-user-rc %s\n' \
      "$key" > "$tmp"
    mv -f "$tmp" "$file"
  fi
  # Readable by sshd running as this account, by nobody else.
  chown "root:$(id -gn "$op")" "$file"
  chmod 640 "$file"
}

create_account() { # <operator>
  local op=$1 home
  getent passwd "$op" >/dev/null || useradd --create-home --user-group --shell /bin/bash "$op"
  home=$(getent passwd "$op" | cut -d: -f6)
  chmod 700 "$home"
  usermod -p '*' "$op"   # no password: SSH key only
  check_identity "$op"
}

allow_ssh() { # <operator>: AllowUsers and its Match block, restored if sshd refuses the result
  local op=$1 tmp backup="$SPILLWAY_ETC/10-spillway.conf.before-operator"
  [[ -e "$backup" ]] || cp -p "$SSHD_DROPIN" "$backup"
  tmp=$(mktemp "$SSHD_DROPIN.tmp.XXXXXX")
  # The Match block stays last: whatever follows it would belong to it.
  { sed -e '/^Match /,$d' -e "s/^AllowUsers .*/AllowUsers $AGENT_USER $op/" "$SSHD_DROPIN"
    printf 'Match User %s\n    AllowTcpForwarding no\n    PermitTunnel no\n' "$op"; } > "$tmp"
  chmod 644 "$tmp"
  cp -p "$SSHD_DROPIN" "$tmp.previous"
  mv -f "$tmp" "$SSHD_DROPIN"
  if ! sshd -t; then
    mv -f "$tmp.previous" "$SSHD_DROPIN"
    die "sshd refuses the new configuration, restored the previous one"
  fi
  rm -f "$tmp.previous"
  systemctl reload-or-restart ssh
}

confirmed() { [[ -f "$CONFIRMED" && "$(cat "$CONFIRMED")" == "$(id -u "$1")" ]]; }

wait_for_confirmation() { # <operator>
  local op=$1 answer
  rm -f "$CONFIRMED"
  cat <<EOF

Nothing has been removed. KEEP THIS SESSION OPEN, and in a second terminal:
  ssh -i ~/.ssh/spillway_operator $op@<this machine>
  /bin/su -
  bash $(readlink -f "${BASH_SOURCE[0]}") confirm
EOF
  while true; do
    read -r -p "Once confirm has succeeded, press Enter here (or type abort): " answer \
      || die "no confirmation: both ways in are kept"
    [[ "$answer" != abort ]] || die "aborted: both ways in are kept"
    ! confirmed "$op" || return 0
    echo "Not confirmed yet."
  done
}

restrict_root() { # <operator> <group>: the operator alone can become root
  local op=$1 group=$2
  # First record only: a re-run must not forget who had su before.
  if [[ ! -e "$PREVIOUS" ]]; then
    others_in_su "$op" "$group" > "$PREVIOUS"
    chmod 600 "$PREVIOUS"
  fi
  # polkit asks the password of an "administrator", root when nobody is in the sudo group:
  # name the operator account, which has no password, so that nobody can answer.
  [[ -d "$POLKIT_DIR" ]] || install -d -m 755 "$POLKIT_DIR"
  printf '// Managed by Spillway.\npolkit.addAdminRule(function(action, subject) {\n    return ["unix-user:%s"];\n});\n' \
    "$op" > "$POLKIT_RULE"
  chmod 644 "$POLKIT_RULE"
  # Last: a failure above leaves su as it was.
  gpasswd -M "$op" "$group" >/dev/null
}

cmd_apply() {
  require_root
  cmd_check
  local op group answer
  op=$(configured_user); group=$(su_group)
  if [[ -z "$op" ]]; then
    read -r -p "Name of the operator account [$DEFAULT_OPERATOR_USER]: " answer || die "no answer"
    op=${answer:-$DEFAULT_OPERATOR_USER}
  fi
  check_identity "$op"
  create_account "$op"
  install_key "$op"
  set_conf_user "$op"
  usermod -aG "$group" "$op"
  allow_ssh "$op"
  # Nothing left to remove: nothing to lose by not asking.
  [[ -z "$(others_in_su "$op" "$group")" ]] || wait_for_confirmation "$op"
  restrict_root "$op" "$group"
  cat <<EOF
Only $op can now become root. Now, from a session of $op (not of $AGENT_USER):
  /bin/su -, then passwd root: the current password was typed from the agents' account.
Close the root sessions opened from $AGENT_USER.
EOF
}

cmd_confirm() {
  require_root
  local op uid login
  op=$(operator_user)
  uid=$(id -u "$op") || die "no account $op"
  login=$(cat "$LOGINUID_FILE" 2>/dev/null || true)
  [[ "$login" == "$uid" ]] || die "this shell does not come from a login of $op: log in with SSH as $op, then /bin/su -"
  printf 'Keys that open %s (compare with your workstation, ssh-keygen -lf):\n' "$op"
  ssh-keygen -l -f "$KEYS_DIR/$op"
  printf '%s\n' "$uid" > "$CONFIRMED"
  chmod 600 "$CONFIRMED"
  echo "Confirmed. Go back to the first session and press Enter."
}

cmd_revert() {
  require_root
  local group user
  group=$(su_group)
  [[ -n "$group" && -f "$PREVIOUS" ]] || die "nothing to revert: the su path was not removed"
  while IFS= read -r user; do
    [[ -z "$user" ]] || { usermod -aG "$group" "$user"; echo "su given back to $user"; }
  done < "$PREVIOUS"
  rm -f "$POLKIT_RULE" "$PREVIOUS" "$CONFIRMED"
  printf '4\n' > "$SPILLWAY_ETC/layout-version"
  echo "Layout back to v4. The operator account is kept."
}

case "${1:-}" in
  plan) cmd_plan ;;
  check) cmd_check ;;
  apply) cmd_apply ;;
  confirm) cmd_confirm ;;
  revert) cmd_revert ;;
  *) echo "usage: $0 plan|check|apply|confirm|revert" >&2; exit 2 ;;
esac
