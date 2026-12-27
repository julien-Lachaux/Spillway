#!/usr/bin/env bash
# spillway-update: install a version of the Spillway tooling from a hashed archive.
# Root only.
#
#   spillway-update <archive.tar> --sha256 <hash>
#
# The operator produces the archive on their workstation, from a ref they chose:
#   git archive <ref> scripts/vps-dev-setup > spillway-tools.tar
# and passes its SHA-256. The archive is first copied into a fresh root-owned
# mktemp -d (700); the hash is checked on that copy, and only that copy is listed
# and extracted, so a file swapped at the given path after the check is never read.
# Installed from the archive:
#   bin/*.sh     -> /usr/local/bin/<name>            (755, root)
#   migrations/  -> /usr/local/lib/spillway/migrations/  (replaced as a whole)
#   agent/*.sh   -> /usr/local/lib/spillway/setup/   (755, root; run by spillway-env setup)
#   runq/server/*, bin/spillway-settings.sh -> /usr/local/lib/spillway/runq/  (755, root; run on a
#                   runner, set up by vps/bootstrap.sh)
#   runq/client/runq-remote -> /usr/local/lib/spillway/runq/client/  (755, root; copied to the
#                   agent's ~/.local/bin by setup/runq-client-setup.sh)
#   verify/verify-workspaces.sh -> /usr/local/lib/spillway/verify/  (spillway-env setup --check)
#   skills/*     -> the agent's ~/.claude/skills/     (as the agent, via runuser,
#                   from a root-owned read-only staging copy the agent can read)
# The archive hash and date are recorded in /etc/spillway/tools-version. When
# /etc/spillway/layout-version is missing, empty or not a number it is (re)set (1
# on a machine that already has agent projects, the latest version on a fresh
# machine). Both files are written atomically. Ends with `spillway-migrate status`;
# with a TTY it offers to run `spillway-migrate apply`.
#
# Test switch: SPILLWAY_TEST_MODE=1 (bats only) is the only way to override paths
# (SPILLWAY_FORCE_PATH, _ETC, _BIN_INSTALL_DIR, _LIB_INSTALL_DIR, _AGENT_USER, _AGENT_HOME,
# each prefixed with SPILLWAY) and to run as non-root (SPILLWAY_ALLOW_NON_ROOT=1). Without it every
# value is a fixed root-owned default and the environment is ignored.
set -euo pipefail

SYSTEM_PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin
TEST_MODE=0; [[ "${SPILLWAY_TEST_MODE:-}" == 1 ]] && TEST_MODE=1
# setting <var> <default> -> the variable's value in test mode, the default otherwise
setting() {
  local v=""
  if (( TEST_MODE )); then v=${!1:-}; fi
  printf '%s\n' "${v:-$2}"
}
# Root script: force a system PATH (a plain su keeps the caller's PATH).
PATH=$(setting SPILLWAY_FORCE_PATH "$SYSTEM_PATH")
SPILLWAY_ETC=$(setting SPILLWAY_ETC /etc/spillway)
BIN_INSTALL_DIR=$(setting SPILLWAY_BIN_INSTALL_DIR /usr/local/bin)
LIB_INSTALL_DIR=$(setting SPILLWAY_LIB_INSTALL_DIR /usr/local/lib/spillway)
AGENT_USER=$(setting SPILLWAY_AGENT_USER spillway-agent)
AGENT_HOME=$(setting SPILLWAY_AGENT_HOME "$(getent passwd "$AGENT_USER" | cut -d: -f6 || true)")
TOOLS_VERSION_FILE="$SPILLWAY_ETC/tools-version"
LAYOUT_FILE="$SPILLWAY_ETC/layout-version"
WORK_DIR=""    # private copy of the archive + extraction dir (700), removed on exit
SKILLS_STAGE="" # read-only copy of skills/ the agent can read, removed on exit
cleanup() {
  [[ -n "${WORK_DIR:-}" ]] && rm -rf "$WORK_DIR"
  [[ -n "${SKILLS_STAGE:-}" ]] && rm -rf "$SKILLS_STAGE"
  return 0
}
trap cleanup EXIT

log() { printf '[spillway-update] %s\n' "$*" >&2; }
die() { printf '[spillway-update] ERROR: %s\n' "$*" >&2; exit 1; }

# write_file <path> <content>: <content> plus a newline, written atomically (temporary
# file in the same folder, then mv), world-readable
write_file() {
  local tmp
  tmp=$(mktemp "$1.tmp.XXXXXX")
  printf '%s\n' "$2" > "$tmp"
  chmod 644 "$tmp"
  mv -f "$tmp" "$1"
}

as_agent() { runuser -u "$AGENT_USER" -- env -i HOME="$AGENT_HOME" PATH=/usr/local/bin:/usr/bin:/bin "$@"; }

installed_expected_version() { # highest NNNN among the installed migrations
  local best=0 f base n
  shopt -s nullglob
  for f in "$LIB_INSTALL_DIR"/migrations/[0-9][0-9][0-9][0-9]-*.sh; do
    base=$(basename "$f"); n=$((10#${base:0:4}))
    (( n > best )) && best=$n
  done
  shopt -u nullglob
  printf '%s\n' "$best"
}

main() {
  [[ $EUID -eq 0 ]] || { (( TEST_MODE )) && [[ "${SPILLWAY_ALLOW_NON_ROOT:-}" == 1 ]]; } || die "root only"
  local archive="" expected=""
  while [[ $# -gt 0 ]]; do
    case "$1" in
      --sha256) expected=${2:?--sha256 needs a hash}; shift 2 ;;
      -h|--help) sed -n '2,30p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
      *) [[ -z "$archive" ]] || die "unexpected argument: $1"; archive=$1; shift ;;
    esac
  done
  [[ -n "$archive" && -n "$expected" ]] || die "usage: spillway-update <archive.tar> --sha256 <hash>"
  [[ -f "$archive" ]] || die "archive not found: $archive"
  [[ "$expected" =~ ^[0-9a-fA-F]{64}$ ]] || die "not a sha256 hash: $expected"
  [[ -n "$AGENT_HOME" && "$AGENT_HOME" == /* ]] || die "cannot find the home of the agent user '$AGENT_USER'"

  # Trust: take a private copy first (root-owned 700 dir), then hash, list and
  # extract that copy only. Hashing the given path and reading it again later
  # would let whoever can write its folder swap the archive in between (TOCTOU).
  local actual copy
  WORK_DIR=$(mktemp -d); chmod 700 "$WORK_DIR"
  copy="$WORK_DIR/tools.tar"
  cp -- "$archive" "$copy"
  actual=$(sha256sum "$copy" | cut -d' ' -f1)
  [[ "${actual,,}" == "${expected,,}" ]] || die "sha256 mismatch (expected $expected, got $actual): refusing before reading the archive"
  # Not grep -q: it stops at the first match, tar fails on the closed pipe, and pipefail turns
  # the match into a failure.
  if tar -tf "$copy" | grep -E '(^|/)\.\.(/|$)|^/' >/dev/null; then
    die "archive contains unsafe paths (absolute or ..), refusing"
  fi

  # An older spillway-update recorded the hash without installing setup/ or all of runq/: install again.
  if [[ -f "$TOOLS_VERSION_FILE" ]] && grep -qx "SHA256=$actual" "$TOOLS_VERSION_FILE" \
     && [[ -d "$LIB_INSTALL_DIR/setup" && -f "$LIB_INSTALL_DIR/runq/runq-gate" ]]; then
    log "tooling already at this version, nothing to install"
  else
    local src f name dir
    mkdir "$WORK_DIR/x"
    tar -xf "$copy" -C "$WORK_DIR/x" --no-same-owner
    src="$WORK_DIR/x/scripts/vps-dev-setup"
    [[ -d "$src/bin" && -d "$src/migrations" ]] || die "archive does not contain scripts/vps-dev-setup with bin/ and migrations/"
    install -d -m 755 "$BIN_INSTALL_DIR" "$LIB_INSTALL_DIR" "$SPILLWAY_ETC"
    for f in "$src"/bin/*.sh; do
      name=$(basename "$f" .sh)
      install -m 755 "$f" "$BIN_INSTALL_DIR/$name"
      [[ $EUID -eq 0 ]] && chown root:root "$BIN_INSTALL_DIR/$name"
    done
    rm -rf "$LIB_INSTALL_DIR/migrations"
    install -d -m 755 "$LIB_INSTALL_DIR/migrations"
    for f in "$src"/migrations/*.sh; do install -m 755 "$f" "$LIB_INSTALL_DIR/migrations/"; done
    # Agent-side setup scripts and the on-machine check, replaced as a whole.
    install -d -m 755 "$LIB_INSTALL_DIR/runq"
    for dir in setup verify runq/client; do
      rm -rf "${LIB_INSTALL_DIR:?}/$dir"
      install -d -m 755 "$LIB_INSTALL_DIR/$dir"
    done
    for f in "$src"/agent/*.sh; do
      [[ ! -f "$f" ]] || install -m 755 "$f" "$LIB_INSTALL_DIR/setup/"
    done
    # Each one moved into place: a runner may be answering its clients. The settings helper first,
    # the programs stop without it.
    for f in "$src/bin/spillway-settings.sh" "$src/runq/server/runq" "$src/runq/server/runq-gate"; do
      [[ -f "$f" ]] || continue
      name=$(basename "$f" .sh)
      install -m 755 "$f" "$LIB_INSTALL_DIR/runq/.$name.new"
      mv -f "$LIB_INSTALL_DIR/runq/.$name.new" "$LIB_INSTALL_DIR/runq/$name"
    done
    f="$src/runq/client/runq-remote"
    [[ ! -f "$f" ]] || install -m 755 "$f" "$LIB_INSTALL_DIR/runq/client/"
    f="$src/verify/verify-workspaces.sh"
    [[ ! -f "$f" ]] || install -m 755 "$f" "$LIB_INSTALL_DIR/verify/"
    if compgen -G "$src/skills/*" >/dev/null; then
      # The agent cannot read WORK_DIR (700): stage skills/ in a root-owned folder it
      # can read but not write, then copy as the agent (never write into its home as
      # root, where a symlink planted by the agent would redirect the write).
      SKILLS_STAGE=$(mktemp -d)
      cp -r "$src"/skills/. "$SKILLS_STAGE"/
      chmod -R u+rwX,go+rX,go-w "$SKILLS_STAGE"
      as_agent install -d "$AGENT_HOME/.claude/skills"
      for f in "$SKILLS_STAGE"/*; do as_agent cp -r "$f" "$AGENT_HOME/.claude/skills/"; done
    fi
    write_file "$TOOLS_VERSION_FILE" "$(printf 'SHA256=%s\nUPDATED=%s' "$actual" "$(date -u +%FT%TZ)")"
    log "installed tooling $actual"
  fi

  # First install on a machine without a valid layout version (missing, empty or not
  # a number): 1 when the machine already has agent projects (the 2026-12-10 layout),
  # the latest version on a fresh machine.
  if [[ ! "$(cat "$LAYOUT_FILE" 2>/dev/null || true)" =~ ^[0-9]+$ ]]; then
    local v=1
    [[ -d "$AGENT_HOME/repos" ]] || v=$(installed_expected_version)
    write_file "$LAYOUT_FILE" "$v"
    log "initialised layout-version to $v"
  fi
  chmod 755 "$SPILLWAY_ETC"
  chmod 644 "$LAYOUT_FILE" "$TOOLS_VERSION_FILE" 2>/dev/null || true

  "$BIN_INSTALL_DIR/spillway-migrate" status

  local cur exp answer
  cur=$(cat "$LAYOUT_FILE"); exp=$(installed_expected_version)
  if [[ "$cur" =~ ^[0-9]+$ ]] && (( cur < exp )); then
    if [[ -t 0 ]]; then
      read -rp "Migrations pending (v$cur -> v$exp). Run 'spillway-migrate apply' now? [y/N] " answer
      [[ "$answer" == [yY] ]] && exec "$BIN_INSTALL_DIR/spillway-migrate" apply
    else
      echo "Migrations pending (v$cur -> v$exp): as root, run 'spillway-migrate apply'." >&2
    fi
  fi
}

if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then main "$@"; fi
