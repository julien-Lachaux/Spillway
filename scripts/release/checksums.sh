#!/usr/bin/env bash
# Check that the built binaries answer the version of the tag, then write their checksums.txt.
# usage: checksums.sh <tag> <directory>
set -euo pipefail

die() { echo "checksums: $*" >&2; exit 1; }

[ $# -eq 2 ] || die "usage: checksums.sh <tag> <directory>"
version=${1#v}
cd "$2"

binaries=(spillway spillway-env spillway-orchestrator spillway-project spillway-log)
for binary in "${binaries[@]}"; do
  answer=$("./$binary" --version) || die "$binary does not run"
  [ "$(cut -d' ' -f2 <<<"$answer")" = "$version" ] ||
    die "$binary answers '$answer', not $version: set the workspace version before tagging"
done
sha256sum "${binaries[@]}" >checksums.txt
cat checksums.txt
