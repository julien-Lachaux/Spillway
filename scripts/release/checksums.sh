#!/usr/bin/env bash
# Check that the built Linux binaries answer the version of the tag, then write the checksums.txt
# of every file of the release (assets.sh), all of them in <directory>.
# usage: checksums.sh <tag> <directory>
set -euo pipefail

die() { echo "checksums: $*" >&2; exit 1; }

[ $# -eq 2 ] || die "usage: checksums.sh <tag> <directory>"
version=${1#v}
# shellcheck source=scripts/release/assets.sh
. "$(dirname "${BASH_SOURCE[0]}")/assets.sh"
cd "$2"

for binary in "${binaries[@]}"; do
  answer=$("./$binary" --version) || die "$binary does not run"
  [ "$(cut -d' ' -f2 <<<"$answer")" = "$version" ] ||
    die "$binary answers '$answer', not $version: set the workspace version before tagging"
done
sha256sum "${assets[@]}" >checksums.txt
cat checksums.txt
