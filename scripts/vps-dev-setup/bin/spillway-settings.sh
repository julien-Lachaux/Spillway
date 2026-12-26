#!/usr/bin/env bash
# spillway-settings: how the Bash tools read their settings. Sourced, never run.
#
# Every setting is named SPILLWAY_<NAME>, in the environment and in the settings files. Until
# 2026-12-22 most had no prefix. While a machine is not migrated (migrations/0004), the former
# <NAME> still works when it is the only one set, with one warning; when both are set, the new
# one wins. This file is the only place that knows about the former names.
#
# In bin/, so that every version of spillway-update installs it, as /usr/local/bin/spillway-settings.
# A tool copied elsewhere (~/.local/bin, a runner) needs a copy of it in the same folder.

# former_name <KEY> -> the name of the setting before the prefix; 1 for a key that always had it
former_name() {
  case "$1" in
    SPILLWAY_ROOT|SPILLWAY_OPERATOR) return 1 ;;
    SPILLWAY_?*) printf '%s\n' "${1#SPILLWAY_}" ;;
    *) return 1 ;;
  esac
}

former_warning() { # <former> <KEY> [<file>]
  printf '[spillway] WARNING: %s is deprecated, rename it to %s%s\n' "$1" "$2" "${3:+ in $3}" >&2
}

# adopt_former <KEY>...: give each unset KEY the value of its former name, with a warning. Set to
# an empty value counts as set. Exported, so that a script started from here does not warn again.
adopt_former() {
  local key former
  for key in "$@"; do
    [[ ! -v $key ]] || continue
    former=$(former_name "$key") || continue
    [[ -v $former ]] || continue
    former_warning "$former" "$key"
    export "$key=${!former}"
  done
}

# conf_key <file> <KEY> -> the name under which a KEY=value file holds this setting: the former
# one when it is the only one there, KEY otherwise
conf_key() {
  local former
  if former=$(former_name "$2") && ! grep -q "^$2=" "$1" 2>/dev/null && grep -q "^$former=" "$1" 2>/dev/null; then
    printf '%s\n' "$former"
  else
    printf '%s\n' "$2"
  fi
}

# conf_raw <file> <KEY> -> value of its last line, whatever it holds; empty if none
conf_raw() { sed -n "s/^$(conf_key "$1" "$2")=//p" "$1" 2>/dev/null | tail -n1; }

# conf_get <file> <KEY> -> value of its last valid line ([A-Za-z0-9._/-]+), empty if none
conf_get() {
  sed -n "s/^$(conf_key "$1" "$2")=\\([A-Za-z0-9._/-][A-Za-z0-9._/-]*\\)$/\\1/p" "$1" 2>/dev/null | tail -n1
}

# conf_warn <file> <KEY>...: one warning per setting the file holds under its former name. The
# readers above are silent (they run several times per command): each tool calls this once.
conf_warn() {
  local file=$1 key name
  shift
  for key in "$@"; do
    name=$(conf_key "$file" "$key")
    [[ "$name" == "$key" ]] || former_warning "$name" "$key" "$file"
  done
}

if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then
  echo "spillway-settings: a library for the Spillway tools, nothing to run" >&2
  exit 2
fi
