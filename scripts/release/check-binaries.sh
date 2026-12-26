#!/usr/bin/env bash
# Check built binaries before a release: each one answers the version of the tag (the desktop
# application, which would open a window, is not started), and runs on the oldest system supported.
# A release is immutable: a binary that does not start stays published.
# usage: check-binaries.sh <tag> <file>...
set -euo pipefail

die() { echo "check-binaries: $*" >&2; exit 1; }

# The C library of Debian 13, the system of the remote environments.
max_glibc=2.41

[ $# -ge 2 ] || die "usage: check-binaries.sh <tag> <file>..."
version=${1#v}
shift

for file in "$@"; do
  name=${file##*/}
  if [[ $name != spillway-desktop* ]]; then
    answer=$("$file" --version) || die "$name does not run"
    [ "$(tr -d '\r' <<<"$answer" | cut -d' ' -f2)" = "$version" ] ||
      die "$name answers '$answer', not $version: set the workspace version before tagging"
  fi
  # Linux executables only.
  [ "$(head -c 4 "$file" | tail -c 3)" = ELF ] || continue
  symbols=$(objdump -T "$file") || die "cannot read the symbols of $name"
  glibc=$(grep -o 'GLIBC_[0-9.]*[0-9]' <<<"$symbols" | cut -d_ -f2 | sort -Vu | tail -n 1) ||
    die "$name names no version of glibc"
  [ "$(printf '%s\n' "$glibc" "$max_glibc" | sort -V | tail -n 1)" = "$max_glibc" ] ||
    die "$name needs glibc $glibc, Debian 13 has $max_glibc: build it on an older system"
done
