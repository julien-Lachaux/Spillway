#!/usr/bin/env bash
# Configure Claude Code for the agent account, so agents launched by the operator do
# not stop on routine permission prompts or on "Trust this repository":
#
#   - merges into ~/.claude/settings.json: permissions.defaultMode = "auto" and an
#     allowlist of local build, test, lint, Git (no push) and read-only Podman commands.
#     Existing keys and rules are kept, nothing is removed. A timestamped backup is
#     written before any change; the file is replaced atomically, mode 600;
#   - installs claude-trust (bin/claude-trust.sh) as ~/.local/bin/claude-trust.
#
# Idempotent. Needs python3 (standard library only).
#
# Run as spillway-agent:
#   bash claude-agent-setup.sh [--dry-run]   # --dry-run prints the merged settings only
set -euo pipefail

# Settings helper: next to this script when it was copied alone, else in the repo or installed.
for SETTINGS_LIB in "$(dirname "${BASH_SOURCE[0]}")"/{.,../bin}/spillway-settings.sh /usr/local/bin/spillway-settings; do
  [[ ! -r "$SETTINGS_LIB" ]] || break
done
# shellcheck source=../bin/spillway-settings.sh
. "$SETTINGS_LIB" || { echo "ERROR: copy bin/spillway-settings.sh next to this script" >&2; exit 1; }
adopt_former SPILLWAY_CLAUDE_SETTINGS SPILLWAY_BIN_DIR SPILLWAY_CLAUDE_TRUST_INSTALLED

SETTINGS="${SPILLWAY_CLAUDE_SETTINGS:-$HOME/.claude/settings.json}"
SPILLWAY_BIN_DIR="${SPILLWAY_BIN_DIR:-$HOME/.local/bin}"
# Next to this script in the repository; once installed by spillway-update (this script in
# /usr/local/lib/spillway/setup/), the root-owned copy in /usr/local/bin.
TRUST_SRC="$(dirname "${BASH_SOURCE[0]}")/../bin/claude-trust.sh"
[[ -f "$TRUST_SRC" ]] || TRUST_SRC="${SPILLWAY_CLAUDE_TRUST_INSTALLED:-/usr/local/bin/claude-trust}"

# Local, non network-writing commands only: never `git push`, never bypassPermissions.
ALLOW_RULES=(
  'Bash(cargo build:*)' 'Bash(cargo test:*)' 'Bash(cargo check:*)' 'Bash(cargo clippy:*)'
  'Bash(cargo fmt:*)' 'Bash(cargo metadata:*)' 'Bash(cargo tree:*)'
  'Bash(bats:*)' 'Bash(shellcheck:*)'
  'Bash(git status:*)' 'Bash(git diff:*)' 'Bash(git log:*)' 'Bash(git show:*)'
  'Bash(git add:*)' 'Bash(git commit:*)' 'Bash(git mv:*)' 'Bash(git rm:*)'
  'Bash(git switch:*)' 'Bash(git checkout:*)' 'Bash(git branch:*)' 'Bash(git fetch:*)'
  'Bash(git worktree list:*)' 'Bash(git rev-parse:*)' 'Bash(git ls-files:*)' 'Bash(git grep:*)'
  'Bash(podman ps:*)' 'Bash(podman inspect:*)' 'Bash(podman info:*)' 'Bash(podman version:*)'
  'Bash(podman network ls:*)' 'Bash(podman network inspect:*)' 'Bash(podman volume ls:*)'
  'Bash(podman images:*)' 'Bash(podman logs:*)'
)
DEFAULT_MODE=auto

die() { printf 'ERROR: %s\n' "$*" >&2; exit 1; }

# merge_settings <settings-file> <dry-run 0|1> <default-mode> <rule>...
# Prints the merged JSON with --dry-run; otherwise writes it (backup + atomic rename)
# only when it differs from the current file.
merge_settings() {
  python3 - "$@" <<'PY'
import json, os, sys, tempfile, time

path, dry_run, mode, rules = sys.argv[1], sys.argv[2] == "1", sys.argv[3], sys.argv[4:]
current = None
data = {}
if os.path.exists(path):
    with open(path) as f:
        current = f.read()
    if current.strip():
        try:
            data = json.loads(current)
        except ValueError as e:
            sys.exit(f"ERROR: {path} is not valid JSON, left untouched: {e}")
if not isinstance(data, dict):
    sys.exit(f"ERROR: {path} is not a JSON object, left untouched")
perms = data.setdefault("permissions", {})
if not isinstance(perms, dict):
    sys.exit(f"ERROR: 'permissions' in {path} is not an object, left untouched")
allow = perms.setdefault("allow", [])
if not isinstance(allow, list):
    sys.exit(f"ERROR: 'permissions.allow' in {path} is not a list, left untouched")
perms["defaultMode"] = mode
for rule in rules:
    if rule not in allow:
        allow.append(rule)

out = json.dumps(data, indent=2) + "\n"
if dry_run:
    sys.stdout.write(out)
    sys.exit(0)
if out == current:
    print(f"{path}: already up to date")
    sys.exit(0)

directory = os.path.dirname(os.path.abspath(path))
os.makedirs(directory, mode=0o700, exist_ok=True)
if current is not None:
    backup = f"{path}.bak-{time.strftime('%Y%m%dT%H%M%SZ', time.gmtime())}"
    n = 1
    while os.path.exists(backup):
        backup = f"{path}.bak-{time.strftime('%Y%m%dT%H%M%SZ', time.gmtime())}-{n}"
        n += 1
    fd = os.open(backup, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
    with os.fdopen(fd, "w") as f:
        f.write(current)
    print(f"backup: {backup}")
fd, tmp = tempfile.mkstemp(dir=directory, prefix=".settings.json.")
try:
    with os.fdopen(fd, "w") as f:
        f.write(out)
    os.chmod(tmp, 0o600)
    os.replace(tmp, path)
except BaseException:
    os.unlink(tmp)
    raise
print(f"{path}: updated")
PY
}

main() {
  local dry_run=0
  case "${1:-}" in
    --dry-run) dry_run=1 ;;
    "") ;;
    *) echo "usage: claude-agent-setup.sh [--dry-run]" >&2; exit 2 ;;
  esac
  # SPILLWAY_ALLOW_ROOT=1 only for the test suite (throwaway HOME, CI running as root).
  [[ $EUID -ne 0 || "${SPILLWAY_ALLOW_ROOT:-}" == 1 ]] || die "run as the agent user, not root"
  command -v python3 >/dev/null || die "python3 is required"

  [[ -f "$TRUST_SRC" ]] || die "claude-trust not found ($TRUST_SRC): the operator must run spillway-update"

  merge_settings "$SETTINGS" "$dry_run" "$DEFAULT_MODE" "${ALLOW_RULES[@]}"
  (( dry_run )) && return 0

  install -d -m 700 "$SPILLWAY_BIN_DIR"
  install -m 755 "$TRUST_SRC" "$SPILLWAY_BIN_DIR/claude-trust"
  install -m 755 "$SETTINGS_LIB" "$SPILLWAY_BIN_DIR/spillway-settings"   # read by claude-trust
  echo "installed: $SPILLWAY_BIN_DIR/claude-trust"
  case ":$PATH:" in
    *":$SPILLWAY_BIN_DIR:"*) ;;
    *) echo "note: add $SPILLWAY_BIN_DIR to PATH at the top of ~/.bashrc (see README)" ;;
  esac
}

if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then
  main "$@"
fi
