#!/usr/bin/env bash
# spillway-git-identity: print the Git identity of a commit made on this environment.
# Every commit names the operator, Spillway Agent and the model (name + version):
#
#   eval "$(spillway-git-identity mistral/devstral-2@25.12)"
#   -> Jane Doe via Spillway Agent (mistral/devstral-2@25.12)
#   eval "$(spillway-git-identity --human)"
#   -> Jane Doe via Spillway Agent (human)
#
# Only the name is set here. The e-mail comes from the Git config, per forge
# (git-identity-setup.sh). user.useConfigOnly makes Git refuse any commit made
# without this name, so a session that forgot to declare its model cannot commit.
set -euo pipefail

# Settings helper: next to this script, in the repo and once installed.
SETTINGS_LIB="$(dirname "${BASH_SOURCE[0]}")/spillway-settings"
[[ -r "$SETTINGS_LIB" ]] || SETTINGS_LIB="$SETTINGS_LIB.sh"
# shellcheck source=spillway-settings.sh
. "$SETTINGS_LIB"
adopt_former SPILLWAY_LIMITS_FILE

# Root-owned settings of the environment. SPILLWAY_OPERATOR in the environment wins.
SPILLWAY_LIMITS_FILE="${SPILLWAY_LIMITS_FILE:-/etc/spillway/environment.conf}"

# operator_name <limits-file> -> $SPILLWAY_OPERATOR, then SPILLWAY_OPERATOR in the file
# (rest of the line, one pair of surrounding double quotes removed), empty otherwise
operator_name() {
  local value="${SPILLWAY_OPERATOR:-}"
  [[ -n "$value" ]] || value=$(conf_raw "$1" SPILLWAY_OPERATOR)
  if [[ "$value" == \"*\" && ${#value} -ge 2 ]]; then value=${value:1:-1}; fi
  printf '%s\n' "$value"
}

# model_label <arg> -> label in parentheses, or failure on an invalid model id
model_label() {
  case "$1" in
    --human) printf 'human\n' ;;
    # provider/model@version, e.g. mistral/devstral-2@25.12, anthropic/claude-opus-5-5@20261101
    *) [[ "$1" =~ ^[a-z0-9][a-z0-9._-]*/[A-Za-z0-9][A-Za-z0-9._:-]*@[A-Za-z0-9][A-Za-z0-9._-]*$ ]] || return 1
       printf '%s\n' "$1" ;;
  esac
}

# identity_name <operator> <label>
identity_name() { printf '%s via Spillway Agent (%s)\n' "$1" "$2"; }

main() {
  [[ $# -eq 1 ]] || { echo "usage: spillway-git-identity <provider/model@version> | --human" >&2; return 2; }
  local label name operator
  label=$(model_label "$1") || { echo "invalid model id '$1': expected provider/model@version" >&2; return 2; }
  operator=$(operator_name "$SPILLWAY_LIMITS_FILE")
  [[ -n "$operator" ]] || { echo "set SPILLWAY_OPERATOR in $SPILLWAY_LIMITS_FILE (as root) to the operator name, e.g. Jane Doe" >&2; return 1; }
  [[ "$operator" =~ ^[^\<\>[:cntrl:]]+$ ]] || { echo "invalid SPILLWAY_OPERATOR" >&2; return 2; }
  name=$(identity_name "$operator" "$label")
  printf 'export GIT_AUTHOR_NAME=%q GIT_COMMITTER_NAME=%q SPILLWAY_MODEL=%q\n' "$name" "$name" "$label"
}

if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then main "$@"; fi
