#!/usr/bin/env bash
# claude-trust: mark folders as trusted ("Trust this repository") in this account's
# Claude Code config, so an agent started there does not stop on the trust prompt.
#
#   claude-trust <absolute-dir>...
#
# Sets projects[<realpath>].hasTrustDialogAccepted = true in ~/.claude.json, creating
# the file and keys if absent and keeping everything else. Concurrent calls are
# serialised with an exclusive lock on ~/.claude.json.lock; the file is replaced
# atomically (temp file + rename) with mode 600.
#
# Exit codes: 0 ok, 1 missing directory or unreadable config, 2 usage.
# Needs python3 (standard library only).
#
# Installed per user as ~/.local/bin/claude-trust by agent/claude-agent-setup.sh.
# Run as the agent account.
set -euo pipefail

# Settings helper: next to this script, or installed.
SETTINGS_LIB="$(dirname "${BASH_SOURCE[0]}")/spillway-settings"
[[ -r "$SETTINGS_LIB" ]] || SETTINGS_LIB="$SETTINGS_LIB.sh"
[[ -r "$SETTINGS_LIB" ]] || SETTINGS_LIB=/usr/local/bin/spillway-settings
# shellcheck source=spillway-settings.sh
. "$SETTINGS_LIB"
adopt_former SPILLWAY_CLAUDE_JSON

SPILLWAY_CLAUDE_JSON="${SPILLWAY_CLAUDE_JSON:-$HOME/.claude.json}"

usage() { echo "usage: claude-trust <absolute-dir>..." >&2; exit 2; }

# --- Pure helpers (unit-tested in tests/claude-trust.bats) -----------------

# check_dirs <dir>... -> exit 2 on a relative path, 1 on a missing directory
check_dirs() {
  local d
  for d in "$@"; do
    [[ "$d" == /* ]] || { echo "claude-trust: not an absolute path: $d" >&2; return 2; }
  done
  for d in "$@"; do
    [[ -d "$d" ]] || { echo "claude-trust: no such directory: $d" >&2; return 1; }
  done
}

# trust_dirs <config> <dir>... -> merge the trust flags into <config> under the lock
trust_dirs() {
  python3 - "$@" <<'PY'
import fcntl, json, os, sys, tempfile

path, dirs = sys.argv[1], sys.argv[2:]
with open(path + ".lock", "a") as lock:
    os.chmod(path + ".lock", 0o600)
    fcntl.flock(lock, fcntl.LOCK_EX)
    data = {}
    if os.path.exists(path) and os.path.getsize(path) > 0:
        try:
            with open(path) as f:
                data = json.load(f)
        except ValueError as e:
            sys.exit(f"claude-trust: {path} is not valid JSON, left untouched: {e}")
    if not isinstance(data, dict):
        sys.exit(f"claude-trust: {path} is not a JSON object, left untouched")
    projects = data.setdefault("projects", {})
    if not isinstance(projects, dict):
        sys.exit(f"claude-trust: 'projects' in {path} is not an object, left untouched")
    for d in dirs:
        real = os.path.realpath(d)
        entry = projects.setdefault(real, {})
        if not isinstance(entry, dict):
            sys.exit(f"claude-trust: projects[{real}] is not an object, left untouched")
        entry["hasTrustDialogAccepted"] = True
        print("trusted:", real)
    fd, tmp = tempfile.mkstemp(dir=os.path.dirname(os.path.abspath(path)), prefix=".claude.json.")
    try:
        with os.fdopen(fd, "w") as f:
            json.dump(data, f, indent=2)
            f.write("\n")
        os.chmod(tmp, 0o600)
        os.replace(tmp, path)
    except BaseException:
        os.unlink(tmp)
        raise
PY
}

main() {
  [[ $# -ge 1 ]] || usage
  case "$1" in -h|--help) usage ;; esac
  check_dirs "$@" || exit $?
  trust_dirs "$SPILLWAY_CLAUDE_JSON" "$@"
}

if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then
  main "$@"
fi
