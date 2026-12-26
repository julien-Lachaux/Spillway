#!/usr/bin/env bash
# run-as: root
# requires: useradd usermod gpasswd getent id sed grep ssh-keygen sshd systemctl runuser tar git perl
# 0006-runner-account: layout v5 -> v6. On a runner whose run queue was installed by hand under the
# agents' account, moves the queue where bootstrap.sh installs it (specs/spec-bootstrap-roles.md):
#   - an account of their own for the runs (operator's decision, 2026-12-26);
#   - programs of root's (/usr/local/lib/spillway/runq), state in /var/lib/spillway/runq;
#   - one source file per client in /etc/spillway/runner-clients, with a name asked here.
# Any other environment: nothing to do, only the layout version changes.
#
# Copied: the bare repositories and the project settings. Left in place, and listed: the old
# programs, working directories, logs and history. The clients' old way in is removed last.
# Interrupted, it can be run again. Afterwards each client changes the user of its SSH alias.
#
# Frozen and self-contained: never edit once released (fix forward), and never call the current
# bin/ and vps/ scripts (they change). Duplication is accepted.
set -euo pipefail

SPILLWAY_ETC="${SPILLWAY_ETC:-/etc/spillway}"
AGENT_USER="${SPILLWAY_AGENT_USER:-spillway-agent}"
AGENT_HOME="${SPILLWAY_AGENT_HOME:-$(getent passwd "$AGENT_USER" | cut -d: -f6)}"
# The paths below are only overridden by the tests.
KEYS_DIR="${SPILLWAY_KEYS_DIR:-/etc/ssh/authorized_keys}"
SSHD_DROPIN="${SPILLWAY_SSHD_DROPIN:-/etc/ssh/sshd_config.d/10-spillway.conf}"
RUNQ_LIB="${SPILLWAY_RUNQ_LIB:-/usr/local/lib/spillway/runq}"
RUNQ_HOME="${SPILLWAY_RUNQ_STATE:-/var/lib/spillway/runq}"

CONF_FILE="$SPILLWAY_ETC/environment.conf"
CLIENTS_DIR="$SPILLWAY_ETC/runner-clients"
OLD="$AGENT_HOME/runq"
TAILNET_SOURCES="100.64.0.0/10,fd7a:115c:a1e0::/48"
ENV_MARKER='# Managed by spillway bootstrap.sh: remove this line to keep your own changes.'

die() { printf 'ERROR: %s\n' "$*" >&2; exit 1; }

configured() { sed -n "s/^$1=//p" "$CONF_FILE" 2>/dev/null | tail -n1 | tr -d '"'; }
runner_user() { local u; u=$(configured SPILLWAY_RUNNER_USER); printf '%s\n' "${u:-spillway-runner}"; }
operator_user() { local u; u=$(configured SPILLWAY_OPERATOR_USER); printf '%s\n' "${u:-spillway-operator}"; }

gate_lines() { grep -E '^[^#].*runq-gate' "$KEYS_DIR/$AGENT_USER" 2>/dev/null || true; }
key_of() { sed -nE 's/^(.* )?ssh-ed25519 (AAAAC3NzaC1lZDI1NTE5AAAAI[A-Za-z0-9+/]{43})( .*)?$/\2/p' <<< "$1"; }
from_of() { sed -nE 's/^([^ ]*,)?from="([^"]*)".*/\2/p' <<< "$1"; }

# Whether a run queue was installed by hand here.
by_hand() {
  [[ -n "$(gate_lines)" ]] || { [[ -z "$(configured SPILLWAY_RUNQ_HOME)" && -d "$OLD/repos" ]]; }
}

as_user() { # <user> <home> <command>...: never as root in a folder that a run can change
  local user=$1 home=$2
  shift 2
  (cd / && runuser -u "$user" -- env -i HOME="$home" PATH=/usr/local/bin:/usr/bin:/bin "$@")
}
as_agent() { as_user "$AGENT_USER" "$AGENT_HOME" "$@"; }
as_runner() { as_user "$(runner_user)" "$(getent passwd "$(runner_user)" | cut -d: -f6)" "$@"; }

# in_tailnet <list>: every address or range lies inside TAILNET_SOURCES
in_tailnet() {
  perl -MSocket=inet_pton,AF_INET,AF_INET6 -e '
    sub bits { my ($a) = @_; my $b = inet_pton($a =~ /:/ ? AF_INET6 : AF_INET, $a); defined $b ? unpack("B*", $b) : undef }
    my @ok = map { m{^(.+)/(\d+)$}; [bits($1), $2] } split /,/, $ARGV[0];
    for my $entry (split /,/, $ARGV[1], -1) {
      my ($address, $length) = $entry =~ m{^([0-9a-fA-F:.]+)(?:/(\d{1,3}))?$} or exit 1;
      my $bits = bits($address) // exit 1;
      $length //= length $bits;
      exit 1 if $length > length $bits or substr($bits, $length) =~ /1/;
      exit 1 unless grep { length $_->[0] == length $bits and $length >= $_->[1]
        and substr($bits, 0, $_->[1]) eq substr($_->[0], 0, $_->[1]) } @ok;
    }' "$TAILNET_SOURCES" "$1"
}

check_queue() {
  local tickets
  tickets=$(as_agent find "$OLD/queue/tickets" -type f 2>/dev/null </dev/null || true)
  [[ -z "$tickets" ]] \
    || die "runs are in the queue: wait for them, or stop them. '~/runq/bin/runq status', as $AGENT_USER, lists them and clears the dead ones"
}

cmd_check() {
  by_hand || return 0
  local user line from keys
  user=$(runner_user)
  [[ -x "$RUNQ_LIB/runq" && -x "$RUNQ_LIB/runq-gate" && -r "$RUNQ_LIB/spillway-settings" ]] \
    || die "$RUNQ_LIB is incomplete: run spillway-update once more, with the same archive"
  [[ "$user" =~ ^[a-z_][a-z0-9_-]{0,30}$ && "$user" != root && "$user" != "$AGENT_USER" && "$user" != "$(operator_user)" ]] \
    || die "the account of the runs cannot be $user"
  if getent passwd "$user" >/dev/null && (( $(id -u "$user") < 1000 )); then die "$user is a system account"; fi
  grep -qE '^AllowUsers ' "$SSHD_DROPIN" || die "$SSHD_DROPIN is missing or has no AllowUsers: run bootstrap.sh first"
  while IFS= read -r line; do
    [[ -n "$line" ]] || continue
    [[ -n "$(key_of "$line")" ]] || die "only ssh-ed25519 keys are accepted for a run queue client: $line"
    from=$(from_of "$line")
    [[ -z "$from" ]] || in_tailnet "$from" || die "from= goes beyond the tailnet, narrow it first: $line"
  done <<< "$(gate_lines)"
  keys=$(gate_lines | while IFS= read -r line; do key_of "$line"; done | sort | uniq -d)
  [[ -z "$keys" ]] || die "a client key is there twice in $KEYS_DIR/$AGENT_USER"
  check_queue
}

cmd_plan() {
  if ! by_hand; then echo "no run queue installed by hand: nothing to do"; return 0; fi
  local user
  user=$(runner_user)
  printf 'runner-account %s (no password, no su, /bin/sh)\n' "$user"
  printf 'copy %s/{repos,projects} %s\n' "$OLD" "$RUNQ_HOME"
  printf 'move-keys %s client(s) of the queue, from %s to %s (a name is asked for each)\n' \
    "$(gate_lines | grep -c . || true)" "$KEYS_DIR/$AGENT_USER" "$CLIENTS_DIR"
  printf 'sshd allow %s, without terminal nor forwarding\n' "$user"
  printf 'set SPILLWAY_ROLES, SPILLWAY_RUNNER_USER, SPILLWAY_RUNQ_HOME in %s\n' "$CONF_FILE"
  printf 'keep %s: programs, working directories, logs and history stay there\n' "$OLD"
  printf 'THEN on each client: the user of its SSH alias becomes %s\n' "$user"
}

put_file() { # <target> <mode>: stdin, moved into place
  local tmp
  tmp=$(mktemp "$1.tmp.XXXXXX")
  cat > "$tmp"
  chmod "$2" "$tmp"
  mv -f "$tmp" "$1"
}

set_conf() { # <KEY> <value>
  [[ "$(configured "$1")" != "$2" ]] || return 0
  { sed "/^$1=/d" "$CONF_FILE"; printf '%s=%s\n' "$1" "$2"; } | put_file "$CONF_FILE" 644
}

create_account() { # <user>
  local user=$1 other
  getent passwd "$user" >/dev/null || useradd --create-home --user-group --shell /bin/sh "$user"
  # /bin/sh: Bash reads ~/.bashrc, which a run can write, even for a forced command.
  usermod -s /bin/sh -p '*' -G "" "$user"
  chmod 700 "$(getent passwd "$user" | cut -d: -f6)"
  for other in "$AGENT_USER" "$(operator_user)"; do
    gpasswd -d "$other" "$(id -gn "$user")" &>/dev/null || true
  done
}

root_only() { # <folder>: neither it nor a folder above can be changed by another account
  local dir
  dir=$(readlink -e "$1") || return 1
  while :; do
    [[ "$(stat -c %u "$dir")" == 0 ]] && (( (8#$(stat -c %a "$dir") & 8#022) == 0 )) || return 1
    [[ "$dir" != / ]] || return 0
    dir=$(dirname "$dir")
  done
}

env_sh() {
  local dir path=/usr/local/bin:/usr/bin:/bin
  for dir in /opt/*/bin; do
    [[ "$dir" =~ ^/[A-Za-z0-9._/+-]+$ && ( -x "$dir/node" || -x "$dir/pnpm" ) ]] || continue
    ! root_only "$dir" || path="$dir:$path"
  done
  printf '%s\n' "$ENV_MARKER" \
    '# Read by runq: an SSH session with a forced command reads no start-up file.' "export PATH=$path"
}

create_state() { # <user>: every folder directly in one of root's
  local user=$1 shared own dir
  shared=$(id -gn "$AGENT_USER") own=$(id -gn "$user")
  install -d -m 755 "$(dirname "$RUNQ_HOME")" "$RUNQ_HOME"
  for dir in queue logs; do
    [[ -d "$RUNQ_HOME/$dir" ]] || mkdir "$RUNQ_HOME/$dir"
    chown "$user:$shared" "$RUNQ_HOME/$dir"
    chmod 2750 "$RUNQ_HOME/$dir"
  done
  for dir in repos work projects; do
    [[ -d "$RUNQ_HOME/$dir" ]] || mkdir "$RUNQ_HOME/$dir"
    chown "$user:$own" "$RUNQ_HOME/$dir"
    chmod 700 "$RUNQ_HOME/$dir"
  done
  [[ -e "$RUNQ_HOME/history.tsv" ]] || : > "$RUNQ_HOME/history.tsv"
  chown "$user:$shared" "$RUNQ_HOME/history.tsv"
  chmod 640 "$RUNQ_HOME/history.tsv"
  [[ -e "$RUNQ_HOME/env.sh" ]] || env_sh | put_file "$RUNQ_HOME/env.sh" 644
}

copy_projects() {
  local dir
  for dir in repos projects; do
    as_agent test -d "$OLD/$dir" </dev/null || continue
    # Read by its owner, written by the runner account: root opens nothing there.
    as_agent tar -C "$OLD/$dir" -cf - . </dev/null | as_runner tar -C "$RUNQ_HOME/$dir" --no-same-owner --no-overwrite-dir -xf -
  done
  # shellcheck disable=SC2016 # expanded by the runner's shell
  as_runner sh -c 'chmod 700 "$1/repos" "$1/projects"
    for repo in "$1"/repos/*.git; do
      [ ! -d "$repo" ] || git -C "$repo" config core.hooksPath "$repo/hooks"
    done
    for dir in tickets term tmp; do mkdir -p -m 2750 "$1/queue/$dir"; done' _ "$RUNQ_HOME" </dev/null
}

named_client() { # <key> -> the client that already has it
  local file
  file=$(grep -lF -- "$1" "$CLIENTS_DIR"/*.pub 2>/dev/null | head -n1) || true
  [[ -z "$file" ]] || basename "$file" .pub
}

adopt_clients() { # the names are asked on the terminal; stdin is kept for that
  local line key from comment default name count=0
  local -a lines
  install -d -m 755 "$CLIENTS_DIR"
  mapfile -t lines < <(gate_lines)
  for line in "${lines[@]}"; do
    key=$(key_of "$line"); from=$(from_of "$line"); count=$((count + 1))
    [[ -z "$(named_client "$key")" ]] || continue
    comment=${line##*"$key"}
    default=$(sed -e 's/.*@//' -e 's/^ *//' <<< "$comment" | tr '[:upper:]' '[:lower:]' | tr -cs 'a-z0-9\n' '-' | sed -e 's/^-*//' -e 's/-*$//' | cut -c1-50)
    default=${default:-client-$count}
    while :; do
      read -r -p "Name of the environment that holds the key '${comment# }' (from ${from:-the tailnet}) [$default]: " name \
        || die "no answer: nothing was removed, run apply again"
      name=${name:-$default}
      if [[ ! "$name" =~ ^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$ ]]; then
        echo "Lowercase letters, digits and dashes, 63 at most."
      elif [[ -e "$CLIENTS_DIR/$name.pub" ]]; then echo "$name is already taken."
      else break; fi
    done
    { [[ -z "$from" ]] || printf '# from: %s\n' "$from"
      printf 'ssh-ed25519 %s\n' "$key"; } | put_file "$CLIENTS_DIR/$name.pub" 644
  done
}

write_keys() { # <user>: the same lines as bootstrap.sh
  local file name from key
  {
    echo "# Managed by spillway bootstrap.sh, from $CLIENTS_DIR - do not edit by hand."
    for file in "$CLIENTS_DIR"/*.pub; do
      [[ -e "$file" ]] || continue
      name=$(basename "$file" .pub)
      from=$(sed -n '1s/^# from: *//p' "$file" | tr -d ' ')
      while IFS= read -r key; do
        printf 'restrict,command="%s/runq-gate %s",from="%s" ssh-ed25519 %s runq %s\n' \
          "$RUNQ_LIB" "$name" "${from:-$TAILNET_SOURCES}" "$key" "$name"
      done < <(sed -nE 's/^ssh-ed25519 ([A-Za-z0-9+/]+)( .*)?$/\1/p' "$file")
    done
  } > "$KEYS_DIR/.$1.new"
  ! grep -q '^restrict' "$KEYS_DIR/.$1.new" || ssh-keygen -l -f "$KEYS_DIR/.$1.new" >/dev/null || die "invalid client key"
  chmod 644 "$KEYS_DIR/.$1.new"
  mv -f "$KEYS_DIR/.$1.new" "$KEYS_DIR/$1"
}

allow_ssh() { # <user>: AllowUsers and its Match block, restored if sshd refuses the result
  local user=$1 previous
  previous=$(cat "$SSHD_DROPIN")
  {
    sed "/^AllowUsers /{/ $user\( \|\$\)/!s/\$/ $user/}" <<< "$previous"
    if ! grep -qx "Match User $user" <<< "$previous"; then
      printf '%s\n' "Match User $user" '    AllowTcpForwarding no' '    AllowStreamLocalForwarding no' \
        '    AllowAgentForwarding no' '    X11Forwarding no' '    PermitTunnel no' '    PermitTTY no' '    PermitUserRC no'
    fi
  } | put_file "$SSHD_DROPIN" 644
  if ! sshd -t; then
    put_file "$SSHD_DROPIN" 644 <<< "$previous"
    die "sshd refuses the new configuration, restored the previous one"
  fi
  systemctl reload-or-restart ssh
}

declare_role() {
  local roles answer
  roles=$(configured SPILLWAY_ROLES)
  if [[ -z "$roles" ]]; then
    read -r -p "Does this environment also have workspaces (dev role)? [Y/n]: " answer || die "no answer"
    if [[ "$answer" == [nN]* ]]; then roles=runner; else roles=dev,runner; fi
  fi
  [[ ",$roles," == *,runner,* ]] || roles+=,runner
  set_conf SPILLWAY_ROLES "$roles"
}

cmd_apply() {
  [[ $EUID -eq 0 || "${SPILLWAY_TEST_MODE:-}" == 1 ]] || die "run as root"
  if ! by_hand; then echo "no run queue installed by hand: nothing to do"; return 0; fi
  cmd_check
  local user kept
  user=$(runner_user)
  adopt_clients
  declare_role
  create_account "$user"
  create_state "$user"
  copy_projects
  write_keys "$user"
  allow_ssh "$user"
  # A run that arrived meanwhile belongs to the old queue: its client keeps its way in.
  check_queue
  set_conf SPILLWAY_RUNNER_USER "$user"
  set_conf SPILLWAY_RUNQ_HOME "$RUNQ_HOME"
  # Last. Only the lines moved above leave.
  kept=$(grep -vE '^[^#].*runq-gate' "$KEYS_DIR/$AGENT_USER" || true)
  printf '%s\n' "$kept" > "$KEYS_DIR/.$AGENT_USER.new"
  chown --reference="$KEYS_DIR/$AGENT_USER" "$KEYS_DIR/.$AGENT_USER.new"
  chmod --reference="$KEYS_DIR/$AGENT_USER" "$KEYS_DIR/.$AGENT_USER.new"
  mv -f "$KEYS_DIR/.$AGENT_USER.new" "$KEYS_DIR/$AGENT_USER"
  cat <<EOM
The run queue now runs as $user. Left to do:
  - on each client, set the user of the SSH alias to $user: run runq-client-setup.sh again with
    SPILLWAY_RUNQ_RUNNER_USER=$user (until then its runs fail with code 69);
  - tools of the runs installed in $AGENT_HOME are out of reach of $user: install them for the
    whole machine, then run bootstrap.sh, which also settles the firewall of the roles;
  - if runs start containers: podman-setup.sh;
  - read $RUNQ_HOME/projects/*/project.conf and prepare: a path in $OLD no longer works.
Kept, to delete once the clients work: $OLD
EOM
}

case "${1:-}" in
  plan) cmd_plan ;;
  check) cmd_check ;;
  apply) cmd_apply ;;
  *) echo "usage: $0 plan|check|apply" >&2; exit 2 ;;
esac
