#!/usr/bin/env bash
# spillway-git-identity: print the Git identity of a commit made on this VPS.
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

SPILLWAY_OPERATOR="${SPILLWAY_OPERATOR:?set SPILLWAY_OPERATOR to the operator name, e.g. Jane Doe}"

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
  local label name
  label=$(model_label "$1") || { echo "invalid model id '$1': expected provider/model@version" >&2; return 2; }
  [[ "$SPILLWAY_OPERATOR" =~ ^[^\<\>[:cntrl:]]+$ ]] || { echo "invalid SPILLWAY_OPERATOR" >&2; return 2; }
  name=$(identity_name "$SPILLWAY_OPERATOR" "$label")
  printf 'export GIT_AUTHOR_NAME=%q GIT_COMMITTER_NAME=%q SPILLWAY_MODEL=%q\n' "$name" "$name" "$label"
}

if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then main "$@"; fi
