#!/usr/bin/env bash
# Check the built Linux binaries (check-binaries.sh), then write the checksums.txt
# of every file of the release (assets.sh), all of them in <directory>.
# usage: checksums.sh <tag> <directory>
set -euo pipefail

die() { echo "checksums: $*" >&2; exit 1; }

[ $# -eq 2 ] || die "usage: checksums.sh <tag> <directory>"
here=$(dirname "$(realpath "${BASH_SOURCE[0]}")")
# shellcheck source=scripts/release/assets.sh
. "$here/assets.sh"
cd "$2"

"$here/check-binaries.sh" "$1" "${binaries[@]/#/./}"
sha256sum "${assets[@]}" >checksums.txt
cat checksums.txt
