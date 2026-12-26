#!/usr/bin/env bash
# Create the draft release of a tag from the built files. The operator signs and publishes it
# (sign.sh): nothing here holds a signing key.
# usage: draft.sh <tag> <directory>
set -euo pipefail

die() { echo "draft: $*" >&2; exit 1; }

[ $# -eq 2 ] || die "usage: draft.sh <tag> <directory>"
tag=$1
# shellcheck source=scripts/release/assets.sh
. "$(dirname "${BASH_SOURCE[0]}")/assets.sh"
cd "$2"

sha256sum --check --strict checksums.txt
# A published release is never rewritten, and a second draft of a tag would be ambiguous.
if gh release view "$tag" >/dev/null 2>&1; then
  die "a release of $tag already exists; delete it first if it is an unpublished draft"
fi
flags=(--draft --verify-tag)
[[ $tag != *-* ]] || flags+=(--prerelease)
gh release create "$tag" "${flags[@]}" --title "$tag" \
  --notes "Spillway \`$tag\`, for Linux and Windows, on x86_64 and ARM64: the five binaries for Linux, \`spillway\` and \`spillway-project\` for Windows, and the desktop application for both. Files without a system in their name are for Linux x86_64. \`checksums.txt\`, which lists them all, is signed with minisign (\`checksums.txt.minisig\`)." \
  "${assets[@]}" checksums.txt
