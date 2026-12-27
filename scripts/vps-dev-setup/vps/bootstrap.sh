#!/usr/bin/env bash
# Bootstrap a Spillway VPS (Debian 13): users, SSH hardening, firewall, Tailscale, and what the
# roles of the environment need (specs/spec-bootstrap-roles.md).
#
#   bootstrap.sh         everything
#   bootstrap.sh keys    only rewrite the restricted keys: of the run queue clients (runner role),
#                        from /etc/spillway/runner-clients/<client>.pub, and of the remote
#                        orchestrators (dev role), from /etc/spillway/orchestrator-clients/<name>.pub
#
# SPILLWAY_ROLES (dev by default) names the roles: dev, runner, orchestrator, comma-separated. It
# is recorded in environment.conf, which then wins; a role is never removed here.
#
# Two SSH users, both key-only, Tailnet-only and without sudo; root SSH login is disabled:
#   - AGENT_USER, for agents and the Spillway client: forwarding is local only, to services on
#     the machine itself (no remote, agent or X11 forwarding); it cannot become root;
#   - OPERATOR_USER, for the human operator: no forwarding; the only user that may use su
#     (pam_wheel, root password required) and the only polkit administrator.
# With the runner role, a third one: RUNNER_USER, under which the runs execute. Its keys only
# reach the run queue (forced command), and it has no way to su either.
# Authorized keys live in /etc/ssh/authorized_keys/<user>, owned by root, so a user cannot add
# its own keys; the operator's file is readable by the operator only.
# On a machine where AGENT_USER still has su (bootstrapped before the operator account), su is
# left as it is: migration 0005 removes it, once the new account is proven to work.
#
# Also creates the environment's settings file, /etc/spillway/environment.conf (root-owned,
# world-readable), from SPILLWAY_ENV_NAME, SPILLWAY_DEV_DOMAIN and SPILLWAY_OPERATOR (required).
# In an existing file only the settings of the roles are added when missing: edit the rest by
# hand, as root.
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

ONLY_KEYS=no
if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then
  case "${1:-}" in
    "") ;;
    keys)
      ONLY_KEYS=yes
      # The machine's own record decides: one left in the shell must not stop a revocation.
      unset SPILLWAY_ROLES
      # Not used by this step.
      : "${SPILLWAY_PUBKEY_FILE:=-}" "${SPILLWAY_ENV_NAME:=-}" "${SPILLWAY_DEV_DOMAIN:=-}" \
        "${SPILLWAY_OPERATOR:=-}" "${SPILLWAY_TS_HOSTNAME:=-}" ;;
    *) echo "usage: bootstrap.sh [keys]" >&2; exit 2 ;;
  esac
fi

AGENT_USER="${SPILLWAY_AGENT_USER:-spillway-agent}"
OPERATOR_USER="${SPILLWAY_OPERATOR_USER:-spillway-operator}"
RUNNER_USER="${SPILLWAY_RUNNER_USER:-spillway-runner}"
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
SPILLWAY_DROP_UNKNOWN_KEYS="${SPILLWAY_DROP_UNKNOWN_KEYS:-no}"
# Both are settled from environment.conf below, before any change.
ROLES="${SPILLWAY_ROLES:-dev}"
HTTPS_REDIRECT="${SPILLWAY_HTTPS_REDIRECT:-}"

# Tailscale address ranges (IPv4 CGNAT range and Tailscale ULA prefix).
TAILNET_SOURCES="100.64.0.0/10,fd7a:115c:a1e0::/48"
KEYS_DIR="/etc/ssh/authorized_keys"
SPILLWAY_POLKIT_DIR=/etc/polkit-1/rules.d
CONF=/etc/spillway/environment.conf
# Run queue clients, one file each, written by root.
CLIENTS_DIR=/etc/spillway/runner-clients
# Remote orchestrators that work on this environment, one file each, written by root.
ORCHESTRATORS_DIR=/etc/spillway/orchestrator-clients
ENV_GATE="/usr/local/bin/spillway-env gate orchestrator"
# The programs of the run queue belong to root: a run cannot change the gate of the next connection.
RUNQ_LIB=/usr/local/lib/spillway/runq
RUNQ_HOME=/var/lib/spillway/runq

log() { printf '\n==> %s\n' "$*"; }
die() {
  printf 'ERROR: %s\n' "$*" >&2
  # This step writes nothing before every check has passed.
  [[ "$ONLY_KEYS" != yes ]] || echo "NOTHING WAS REVOKED OR ADDED: the keys installed before still give access." >&2
  exit 1
}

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
  valid_roles "$ROLES" || return 1
  [[ "$RUNNER_USER" =~ ^[a-z_][a-z0-9_-]{0,30}$ && "$RUNNER_USER" != root \
    && "$RUNNER_USER" != "$AGENT_USER" && "$RUNNER_USER" != "$OPERATOR_USER" ]] \
    || { echo "invalid SPILLWAY_RUNNER_USER (not root, the agent user or the operator's account): $RUNNER_USER" >&2; return 1; }
  [[ "$HTTPS_REDIRECT" =~ ^(yes|no)?$ ]] \
    || { echo "SPILLWAY_HTTPS_REDIRECT must be yes or no: $HTTPS_REDIRECT" >&2; return 1; }
  ts_tags >/dev/null
}

# --- Roles (tested in tests/bootstrap.bats) --------------------------------

# valid_roles <list> -> 0 for dev, runner, orchestrator, comma-separated, each named once
valid_roles() {
  local role seen=,
  for role in ${1//,/ }; do
    case "$role" in
      dev|runner|orchestrator) ;;
      sensei) echo "invalid SPILLWAY_ROLES: sensei is the local environment only" >&2; return 1 ;;
      *) echo "invalid SPILLWAY_ROLES: unknown role $role" >&2; return 1 ;;
    esac
    [[ "$seen" != *",$role,"* ]] || { echo "invalid SPILLWAY_ROLES: $role is named twice" >&2; return 1; }
    seen+="$role,"
  done
  [[ "$seen" == ",$1," ]] || { echo "invalid SPILLWAY_ROLES (e.g. dev,runner): $1" >&2; return 1; }
}

has_role() { [[ ",$ROLES," == *",$1,"* ]]; }

# recorded <file> <KEY> -> its value, without surrounding quotes; empty when there is none
recorded() { conf_raw "$1" "$2" | sed 's/^"\(.*\)"$/\1/'; }

# settle_roles <file>: ROLES, HTTPS_REDIRECT, RUNNER_USER and the tag names from the file and the
# variables. 1 when a variable contradicts what the file records.
settle_roles() {
  local roles redirect runner home key value
  roles=$(recorded "$1" SPILLWAY_ROLES)
  if [[ -n "$roles" ]]; then
    # spillway-env accepts spaces around a name. A role that is not recognized would leave the keys
    # of its clients as they are, without a word.
    roles=$(sed -E 's/^[[:space:]]+|[[:space:]]+$//g; s/[[:space:]]*,[[:space:]]*/,/g' <<< "$roles")
    valid_roles "$roles" || return 1
    if [[ -n "${SPILLWAY_ROLES:-}" && "$(tr , '\n' <<< "$roles" | sort)" != "$(tr , '\n' <<< "$SPILLWAY_ROLES" | sort)" ]]; then
      echo "SPILLWAY_ROLES is $SPILLWAY_ROLES but $1 says $roles: edit the file, or ask with 'spillway-env environment request-roles'" >&2
      return 1
    fi
    ROLES=$roles
  fi
  runner=$(recorded "$1" SPILLWAY_RUNNER_USER)
  if [[ -n "$runner" ]]; then
    if [[ "${SPILLWAY_RUNNER_USER:-$runner}" != "$runner" ]]; then
      echo "SPILLWAY_RUNNER_USER is $SPILLWAY_RUNNER_USER but $1 says $runner: the queue belongs to that account" >&2
      return 1
    fi
    RUNNER_USER=$runner
  fi
  home=$(recorded "$1" SPILLWAY_RUNQ_HOME)
  if [[ -n "$home" && "$home" != "$RUNQ_HOME" ]]; then
    echo "$1 puts the run queue in $home: only $RUNQ_HOME is supported" >&2
    return 1
  fi
  redirect=$(recorded "$1" SPILLWAY_HTTPS_REDIRECT)
  HTTPS_REDIRECT=${HTTPS_REDIRECT:-$redirect}
  if [[ -z "$HTTPS_REDIRECT" ]]; then
    if has_role dev; then HTTPS_REDIRECT=yes; else HTTPS_REDIRECT=no; fi
  fi
  for key in SPILLWAY_TS_TAG_DEV SPILLWAY_TS_TAG_RUNNER SPILLWAY_TS_TAG_ORCHESTRATOR; do
    value=$(recorded "$1" "$key")
    [[ -n "${!key:-}" || -z "$value" ]] || printf -v "$key" '%s' "$value"
  done
}

# ts_tags -> the tags of this machine, comma-separated: the base one and one per role
ts_tags() {
  local tags=$SPILLWAY_TS_TAG role name tag
  for role in dev runner orchestrator; do
    has_role "$role" || continue
    name=SPILLWAY_TS_TAG_${role^^}
    tag=${!name:-tag:spillway-$role}
    [[ ",$tags," == *",$tag,"* ]] || tags+=",$tag"
  done
  [[ "$tags" =~ ^tag:[a-z0-9-]+(,tag:[a-z0-9-]+)*$ ]] \
    || { echo "invalid Tailscale tag (tag:<lowercase letters, digits, dashes>): $tags" >&2; return 1; }
  printf '%s\n' "$tags"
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

# --- Restricted keys (tested in tests/bootstrap.bats) ----------------------

# bare_keys <file> -> 0 when every line is a public key without options, a comment or empty
bare_keys() {
  local line
  line=$(grep -vE '^(#.*|[[:space:]]*|(ssh|ecdsa|sk)-[a-z0-9@.-]+ AAAA[A-Za-z0-9+/=]+( .*)?)$' "$1" | head -n1) || true
  [[ -z "$line" ]] || { echo "$1: not a bare public key (options are written by this script): $line" >&2; return 1; }
}

# tailnet_only <list> -> the addresses and ranges, when each one lies inside TAILNET_SOURCES
tailnet_only() {
  perl -MSocket=inet_pton,AF_INET,AF_INET6 -e '
    my @ok = map { m{^(.+)/(\d+)$}; [bits($1), $2] } split /,/, $ARGV[0];
    sub bits { my ($a) = @_; my $b = inet_pton($a =~ /:/ ? AF_INET6 : AF_INET, $a); defined $b ? unpack("B*", $b) : undef }
    my @out;
    for my $entry (split /,/, $ARGV[1], -1) {
      $entry =~ s/^ +| +$//g;
      my ($address, $length) = $entry =~ m{^([0-9a-fA-F:.]+)(?:/(\d{1,3}))?$} or exit 1;
      my $bits = bits($address) // exit 1;
      $length //= length $bits;
      # sshd ignores a range whose address goes beyond its mask.
      exit 1 if $length > length $bits or substr($bits, $length) =~ /1/;
      exit 1 unless grep { length $_->[0] == length $bits and $length >= $_->[1]
        and substr($bits, 0, $_->[1]) eq substr($_->[0], 0, $_->[1]) } @ok;
      push @out, $entry;
    }
    @out or exit 1;
    print join(",", @out), "\n"' "$TAILNET_SOURCES" "$1"
}

# runner_keys <folder> -> the authorized keys of the run queue clients, one <client>.pub file
# each. The forced command is built from the name of the file alone. 1 at the first invalid file.
runner_keys() { restricted_keys runner "$1"; }

# orchestrator_keys <folder> -> the same for the remote orchestrators. The forced command names the
# projects of the line '# projects:', the only content of a file that enters it.
orchestrator_keys() { restricted_keys orchestrator "$1"; }

restricted_keys() {
  local LC_ALL=C kind=$1 dir=$2 file name line number from count head projects words command seen=" "
  local project='[A-Za-z0-9][A-Za-z0-9._-]*(/[A-Za-z0-9][A-Za-z0-9._-]*)?'
  refuse() { echo "$file${number:+, line $number}: $1" >&2; }
  for file in "$dir"/*.pub; do
    [[ -e "$file" || -L "$file" ]] || continue
    number=""
    name=$(basename "$file" .pub)
    [[ "$name" =~ ^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$ ]] \
      || { refuse "the name of a client has lowercase letters, digits and dashes, 63 at most"; return 1; }
    [[ -f "$file" && ! -L "$file" && -O "$file" ]] && (( (8#$(stat -c %a "$file") & 8#022) == 0 )) \
      || { refuse "must be a plain file of root's that nobody else can write"; return 1; }
    from=$TAILNET_SOURCES number=0 count=0 head=0 projects=""
    while IFS= read -r line || [[ -n "$line" ]]; do
      number=$((number + 1))
      if [[ "$line" =~ ^#[[:space:]]*from[[:space:]]*:(.*)$ ]]; then
        # Elsewhere it would be taken for a comment, and the key left open to the whole tailnet.
        (( number == ++head )) || { refuse "'# from:' must be the first line"; return 1; }
        from=$(tailnet_only "${BASH_REMATCH[1]}") \
          || { refuse "'# from:' takes addresses or ranges inside $TAILNET_SOURCES"; return 1; }
      elif [[ "$kind" == orchestrator && "$line" =~ ^#[[:space:]]*projects[[:space:]]*:(.*)$ ]]; then
        (( number == ++head )) && [[ -z "$projects" ]] \
          || { refuse "'# projects:' must come first, once"; return 1; }
        read -ra words <<< "${BASH_REMATCH[1]}"
        projects="${words[*]}"
        [[ "$projects" =~ ^$project(\ $project)*$ ]] \
          || { refuse "'# projects:' takes <project> or <group>/<project>, separated by spaces"; return 1; }
      elif [[ "$line" =~ ^ssh-ed25519\ (AAAAC3NzaC1lZDI1NTE5AAAAI[A-Za-z0-9+/]{43})(\ .*)?$ ]]; then
        [[ "$seen" != *" ${BASH_REMATCH[1]} "* ]] || { refuse "this key is already there"; return 1; }
        seen+="${BASH_REMATCH[1]} "
        count=$((count + 1))
        if [[ "$kind" == runner ]]; then
          command="$RUNQ_LIB/runq-gate $name"
        else
          [[ -n "$projects" ]] || { refuse "'# projects:' must come before the key"; return 1; }
          command="$ENV_GATE $projects"
        fi
        printf 'restrict,command="%s",from="%s" ssh-ed25519 %s %s %s\n' \
          "$command" "$from" "${BASH_REMATCH[1]}" "$([[ "$kind" == runner ]] && echo runq || echo orchestrator)" "$name"
      elif [[ ! "$line" =~ ^(#.*|[[:space:]]*)$ ]]; then
        refuse "expected a bare ssh-ed25519 public key, without options"; return 1
      fi
    done < "$file"
    number=""
    (( count > 0 )) || { refuse "holds no key: delete the file to remove the client"; return 1; }
  done
}

# not_orchestrators <file> -> its lines, without those this script wrote for a remote orchestrator
not_orchestrators() {
  grep -vE "^restrict,command=\"$ENV_GATE [A-Za-z0-9 ./_-]+\",from=\"[0-9a-fA-F:./,]+\" ssh-ed25519 [A-Za-z0-9+/]+ orchestrator [a-z0-9-]+$" "$1" || [[ $? -eq 1 ]]
}

# unknown_keys <installed file> <new file> -> the installed lines whose key is not in the new file.
# Those this script wrote for a run queue client or an orchestrator are not unknown: it was removed.
unknown_keys() {
  local line known key
  [[ -e "$1" ]] || return 0
  known=" $(key_blobs "$2" | tr '\n' ' ') "
  while IFS= read -r line || [[ -n "$line" ]]; do
    [[ ! "$line" =~ ^(#.*|[[:space:]]*)$ ]] || continue
    [[ ! "$line" =~ ^restrict,command=\"$RUNQ_LIB/runq-gate\ [a-z0-9-]+\",from=\"[0-9a-fA-F:./,]+\"\ ssh-ed25519\ [A-Za-z0-9+/]+\ runq\ [a-z0-9-]+$ ]] || continue
    key=$(key_blobs /dev/stdin <<< "$line")
    [[ -n "$key" && "$known" == *" $key "* ]] || printf '%s\n' "$line"
  done < <(not_orchestrators "$1")
}

# key_blobs <file> -> the key of each line, without its options and comment
key_blobs() {
  sed -nE 's/^(.* )?((ssh|ecdsa|sk)-[a-z0-9@.-]+) (AAAA[A-Za-z0-9+/=]+)( .*)?$/\4/p' "$1"
}

# refuse_unknown_keys <installed file> <new file>: 1, with the lines, unless they may be dropped
refuse_unknown_keys() {
  local unknown
  unknown=$(unknown_keys "$1" "$2")
  [[ -n "$unknown" && "$SPILLWAY_DROP_UNKNOWN_KEYS" != yes ]] || return 0
  { echo "$1 holds keys that no source file has:"; printf '%s\n' "$unknown"
    echo "A run queue client goes in $CLIENTS_DIR/<client>.pub, a remote orchestrator in $ORCHESTRATORS_DIR/<name>.pub, a key that opens a shell in SPILLWAY_PUBKEY_FILE."
    echo "SPILLWAY_DROP_UNKNOWN_KEYS=yes removes them instead."; } >&2
  return 1
}

# --- Run queue (tested in tests/bootstrap.bats) ----------------------------

# root_only <folder> -> 0 when neither it nor a folder above can be changed by another account
root_only() {
  local dir
  dir=$(readlink -e "$1") || return 1
  while :; do
    [[ -d "$dir" && "$(stat -c %u "$dir")" == 0 ]] || return 1
    (( (8#$(stat -c %a "$dir") & 8#022) == 0 )) || return 1
    [[ "$dir" != / ]] || return 0
    dir=$(dirname "$dir")
  done
}

ENV_MARKER='# Managed by spillway bootstrap.sh: remove this line to keep your own changes.'
# env_sh <folder>... -> env.sh of the queue: a PATH with the system folders and those of <folder>
# that hold a tool of the runs and that no other account can change
env_sh() {
  local dir path=/usr/local/bin:/usr/bin:/bin
  for dir in "$@"; do
    [[ ":$path:" != *":$dir:"* && "$dir" =~ ^/[A-Za-z0-9._/+-]+$ ]] || continue
    [[ -x "$dir/node" || -x "$dir/pnpm" ]] || continue
    if root_only "$dir"; then path="$dir:$path"
    else echo "$dir left out of the PATH of the runs: another account can change it" >&2; fi
  done
  printf '%s\n' "$ENV_MARKER" \
    '# Read by runq: an SSH session with a forced command reads no start-up file.' "export PATH=$path"
}

# put_file <target> <mode>: stdin to a file of the caller's, replaced at once, only when it differs
put_file() {
  local tmp
  tmp=$(mktemp "$1.tmp.XXXXXX")
  cat > "$tmp"
  chmod "$2" "$tmp"
  if cmp -s "$tmp" "$1" && [[ "$(stat -c %a "$1")" == "$2" ]]; then rm -f "$tmp"; return 0; fi
  mv -f "$tmp" "$1"
  echo "written: $1"
}

# sshd_dropin -> content of the sshd drop-in. The Match blocks stay last.
sshd_dropin() {
  cat <<EOF
# Managed by spillway bootstrap.sh - do not edit by hand.
AuthorizedKeysFile $KEYS_DIR/%u
PermitRootLogin no
PasswordAuthentication no
KbdInteractiveAuthentication no
AuthenticationMethods publickey
AllowUsers $AGENT_USER $OPERATOR_USER$(has_role runner && printf ' %s' "$RUNNER_USER")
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
  has_role runner || return 0
  # Its keys are restricted one by one too; this also holds for a key added by mistake.
  cat <<EOF
Match User $RUNNER_USER
    AllowTcpForwarding no
    AllowStreamLocalForwarding no
    AllowAgentForwarding no
    X11Forwarding no
    PermitTunnel no
    PermitTTY no
    PermitUserRC no
EOF
}

# nftables_conf -> the firewall. Own table only, no "flush ruleset": that would wipe Tailscale's
# rules on reload.
nftables_conf() {
  local public_ssh_rule="" web=""
  if [[ "$SPILLWAY_ALLOW_PUBLIC_SSH" == "yes" ]]; then
    public_ssh_rule='tcp dport 22 accept comment "temporary: bootstrap only"'
  fi
  local tailnet='tcp dport 22 accept comment "SSH"'
  if [[ "$HTTPS_REDIRECT" == yes ]]; then
    tailnet='tcp dport { 22, 443, 8443 } accept comment "SSH, HTTPS (redirected to 8443)"'
    web='  # Rootless Traefik listens on 8443: expose it as 443 on the Tailnet only,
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
'
  fi
  cat <<EOF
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
    iifname "tailscale0" $tailnet
    udp dport 41641 accept comment "tailscale direct connections"
    ip6 saddr fe80::/10 udp dport 546 accept comment "DHCPv6 replies"
    $public_ssh_rule
  }
  chain forward {
    type filter hook forward priority filter; policy drop;
  }
$web}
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

# role_settings <file>: record the settings of the roles there (mode 644). The other lines are kept.
role_settings() {
  local key text line settings=("SPILLWAY_ROLES=$ROLES" "SPILLWAY_HTTPS_REDIRECT=$HTTPS_REDIRECT")
  if has_role runner; then
    settings+=("SPILLWAY_RUNNER_USER=$RUNNER_USER" "SPILLWAY_RUNQ_HOME=$RUNQ_HOME")
  fi
  for key in SPILLWAY_TS_TAG_DEV SPILLWAY_TS_TAG_RUNNER SPILLWAY_TS_TAG_ORCHESTRATOR; do
    [[ -z "${!key:-}" ]] || settings+=("$key=${!key}")
  done
  text=$(cat "$1")
  for line in "${settings[@]}"; do
    key=${line%%=*}
    [[ "$(recorded "$1" "$key")" != "${line#*=}" ]] || continue
    text=$(grep -v "^$key=" <<< "$text" || true; printf '%s\n' "$line")
  done
  put_file "$1" 644 <<< "$text"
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
settle_roles "$CONF" || die "nothing changed"
[[ "$SPILLWAY_DROP_UNKNOWN_KEYS" =~ ^(yes|no)$ ]] || die "SPILLWAY_DROP_UNKNOWN_KEYS must be yes or no"
WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT

# key_place <file> -> where the operator finds its keys: some files are temporary
key_place() {
  case "$1" in
    "$WORK/orchestrators") echo "in $ORCHESTRATORS_DIR" ;;
    "$WORK/agent") echo "one that opens a shell ($KEYS_DIR/$AGENT_USER)" ;;
    *) echo "one that opens a shell ($1)" ;;
  esac
}

# prepare_runner_keys <file of shell keys>...: the keys of the clients in $WORK/runner, or stop
prepare_runner_keys() {
  local file
  runner_keys "$CLIENTS_DIR" > "$WORK/runner" || die "invalid run queue client, keys unchanged"
  [[ ! -s "$WORK/runner" ]] || ssh-keygen -l -f "$WORK/runner" >/dev/null || die "invalid client key, keys unchanged"
  for file in "$@"; do
    [[ ! -e "$file" ]] || separate_keys "$file" "$WORK/runner" \
      || die "a key of $CLIENTS_DIR is also $(key_place "$file"), keys unchanged"
  done
  refuse_unknown_keys "$KEYS_DIR/$RUNNER_USER" "$WORK/runner" || die "keys unchanged"
}
write_runner_keys() {
  { echo "# Managed by spillway bootstrap.sh, from $CLIENTS_DIR - do not edit by hand."
    cat "$WORK/runner"; } | put_file "$KEYS_DIR/$RUNNER_USER" 644
  echo "Run queue clients: $(sed -E 's/.* //' "$WORK/runner" | sort -u | tr '\n' ' ')"
}

# prepare_orchestrator_keys <file of shell keys>...: their keys in $WORK/orchestrators, or stop
prepare_orchestrator_keys() {
  local file
  orchestrator_keys "$ORCHESTRATORS_DIR" > "$WORK/orchestrators" || die "invalid orchestrator, keys unchanged"
  [[ ! -s "$WORK/orchestrators" ]] || ssh-keygen -l -f "$WORK/orchestrators" >/dev/null || die "invalid orchestrator key, keys unchanged"
  for file in "$@"; do
    [[ ! -e "$file" ]] || separate_keys "$file" "$WORK/orchestrators" \
      || die "a key of $ORCHESTRATORS_DIR is also $(key_place "$file"), keys unchanged"
  done
}

if [[ "$ONLY_KEYS" == yes ]]; then
  operator_keys="$KEYS_DIR/$(o=$(recorded_operator "$CONF"); echo "${o:-$OPERATOR_USER}")"
  runner=no
  if has_role runner && [[ -n "$(recorded "$CONF" SPILLWAY_RUNNER_USER)" && -x "$RUNQ_LIB/runq-gate" ]]; then runner=yes; fi
  # The keys that open a shell stay as they are: their source file is not kept on this machine.
  : > "$WORK/agent"
  [[ ! -f "$KEYS_DIR/$AGENT_USER" ]] || not_orchestrators "$KEYS_DIR/$AGENT_USER" > "$WORK/agent"
  # Without the role dev, the lines of orchestrators left there are removed.
  agent=no
  if has_role dev || { [[ -f "$KEYS_DIR/$AGENT_USER" ]] && ! cmp -s "$WORK/agent" "$KEYS_DIR/$AGENT_USER"; }; then agent=yes; fi
  if [[ "$runner" == no && "$agent" == no ]]; then
    ! has_role runner || die "the run queue is not installed yet: run bootstrap.sh without 'keys' first"
    echo "Nothing to write: this environment has neither the role dev nor runner, and no restricted key is installed."
    exit 0
  fi
  # Everything is checked before the first change.
  : > "$WORK/orchestrators"
  if has_role dev; then
    [[ -f "$KEYS_DIR/$AGENT_USER" ]] || die "no keys of $AGENT_USER here: run bootstrap.sh first"
    prepare_orchestrator_keys "$WORK/agent" "$operator_keys"
  fi
  if [[ "$runner" == yes ]]; then
    prepare_runner_keys "$KEYS_DIR/$AGENT_USER" "$operator_keys" "$WORK/orchestrators"
    write_runner_keys
  fi
  if [[ "$agent" == yes ]]; then
    has_role dev || echo "No role dev here: no orchestrator keeps its access, whatever $ORCHESTRATORS_DIR holds"
    cat "$WORK/agent" "$WORK/orchestrators" | put_file "$KEYS_DIR/$AGENT_USER" 644
    echo "Remote orchestrators: $(sed -E 's/.* //' "$WORK/orchestrators" | sort -u | tr '\n' ' ')"
  fi
  exit 0
fi
# An account already recorded is kept unless another is asked for.
if [[ -z "${SPILLWAY_OPERATOR_USER:-}" ]]; then
  operator=$(recorded_operator "$CONF")
  OPERATOR_USER=${operator:-$OPERATOR_USER}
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
bare_keys "$SPILLWAY_PUBKEY_FILE" || die "nothing changed"
refuse_unknown_keys "$KEYS_DIR/$AGENT_USER" "$SPILLWAY_PUBKEY_FILE" || die "nothing changed"
: > "$WORK/orchestrators"
if has_role dev; then prepare_orchestrator_keys "$SPILLWAY_PUBKEY_FILE" "$SPILLWAY_OPERATOR_PUBKEY_FILE"; fi
if has_role runner; then
  # In the archive, or already installed by spillway-update.
  RUNQ_SRC="$(dirname "${BASH_SOURCE[0]}")/../runq/server"
  [[ -r "$RUNQ_SRC/runq" ]] || RUNQ_SRC=$RUNQ_LIB
  [[ -r "$RUNQ_SRC/runq" && -r "$RUNQ_SRC/runq-gate" ]] \
    || die "the runner role needs runq/server/: run this script from the whole scripts/vps-dev-setup folder"
  if id "$RUNNER_USER" &>/dev/null && (( $(id -u "$RUNNER_USER") < 1000 )); then
    die "$RUNNER_USER is a system account: choose another SPILLWAY_RUNNER_USER"
  fi
  prepare_runner_keys "$SPILLWAY_PUBKEY_FILE" "$SPILLWAY_OPERATOR_PUBKEY_FILE" "$WORK/orchestrators"
fi

# --- Packages and automatic security updates -------------------------------
log "Packages"
export DEBIAN_FRONTEND=noninteractive
apt-get update -q
apt-get -y -q full-upgrade
apt-get -y -q install nftables unattended-upgrades apt-listchanges \
  curl ca-certificates gnupg systemd-container
if has_role runner; then apt-get -y -q install git; fi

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
create_environment_conf "$CONF"
role_settings "$CONF"
chown root:root "$CONF"
chmod 644 "$CONF"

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
if has_role runner; then
  # /bin/sh (dash): Bash reads ~/.bashrc, which a run can write, even for a forced command.
  id "$RUNNER_USER" &>/dev/null || useradd --create-home --user-group --shell /bin/sh "$RUNNER_USER"
  usermod -s /bin/sh -p '*' -G "" "$RUNNER_USER"   # no password, and its own group only
  chmod 700 "$(getent passwd "$RUNNER_USER" | cut -d: -f6)"
  for u in "$AGENT_USER" "$OPERATOR_USER"; do
    gpasswd -d "$u" "$(id -gn "$RUNNER_USER")" &>/dev/null || true
  done
fi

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
install_keys() { # <user> <group> <mode> <public-key-file> [<more options> [<restricted lines>]]
  { authorized_keys "$4" "${5:-}"; [[ -z "${6:-}" ]] || cat "$6"; } > "$KEYS_DIR/$1.tmp"
  chown "root:$2" "$KEYS_DIR/$1.tmp"
  chmod "$3" "$KEYS_DIR/$1.tmp"
  mv "$KEYS_DIR/$1.tmp" "$KEYS_DIR/$1"
}
install_keys "$AGENT_USER" root 644 "$SPILLWAY_PUBKEY_FILE" "" "$WORK/orchestrators"
# Readable by sshd running as the operator, by nobody else.
install_keys "$OPERATOR_USER" "$(id -gn "$OPERATOR_USER")" 640 "$SPILLWAY_OPERATOR_PUBKEY_FILE" no-port-forwarding

# --- Run queue --------------------------------------------------------------
if has_role runner; then
  log "Run queue"
  install -d -m 755 -o root -g root "$CLIENTS_DIR" "$(dirname "$RUNQ_LIB")" "$RUNQ_LIB" "$(dirname "$RUNQ_HOME")" "$RUNQ_HOME"
  # The settings helper first: the programs stop without it.
  put_file "$RUNQ_LIB/spillway-settings" 755 < "$SETTINGS_LIB"
  if [[ "$RUNQ_SRC" != "$RUNQ_LIB" ]]; then
    put_file "$RUNQ_LIB/runq" 755 < "$RUNQ_SRC/runq"
    put_file "$RUNQ_LIB/runq-gate" 755 < "$RUNQ_SRC/runq-gate"
  fi
  # All directly in a folder of root's: nothing here follows a path that a run can change. The
  # agents' group reads the queue and the logs (spillway-env run list), never the projects.
  agent_group=$(id -gn "$AGENT_USER")
  install -d -m 2750 -o "$RUNNER_USER" -g "$agent_group" "$RUNQ_HOME/queue" "$RUNQ_HOME/logs"
  install -d -m 700 -o "$RUNNER_USER" -g "$(id -gn "$RUNNER_USER")" "$RUNQ_HOME"/{repos,work,projects}
  [[ -e "$RUNQ_HOME/history.tsv" ]] || install -m 640 /dev/null "$RUNQ_HOME/history.tsv"
  chown "$RUNNER_USER:$agent_group" "$RUNQ_HOME/history.tsv"
  chmod 640 "$RUNQ_HOME/history.tsv"
  if [[ ! -e "$RUNQ_HOME/env.sh" ]] || grep -qxF "$ENV_MARKER" "$RUNQ_HOME/env.sh"; then
    env_sh /opt/*/bin | put_file "$RUNQ_HOME/env.sh" 644
  else
    echo "$RUNQ_HOME/env.sh: changed by hand, kept"
  fi
  # As the runner account (runq drops root by itself): creates the rest of the queue, and proves
  # that the programs work.
  "$RUNQ_LIB/runq" status
  write_runner_keys
fi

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
if tailscale status &>/dev/null; then
  echo "Already on the tailnet, tags unchanged. Expected: $(ts_tags) (admin console, Machines, Edit ACL tags)"
else
  ts_args=(--hostname="$SPILLWAY_TS_HOSTNAME" --advertise-tags="$(ts_tags)" --ssh=false)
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
log "Firewall (public SSH: $SPILLWAY_ALLOW_PUBLIC_SSH, HTTPS: $HTTPS_REDIRECT)"
nftables_conf > /etc/nftables.conf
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
