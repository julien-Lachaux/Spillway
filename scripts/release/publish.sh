#!/usr/bin/env bash
# On the operator's workstation: publish the signed draft release of a tag, after checking its
# files and its signature again. Publishing cannot be undone: releases are immutable, so a missing
# or wrong signature could not be added or replaced afterwards.
# Run from a clone of Spillway, with `gh` logged in. See docs/en/releases.md.
# usage: publish.sh <tag> <public-key>
set -euo pipefail

die() { echo "publish: $*" >&2; exit 1; }

[ $# -eq 2 ] || die "usage: publish.sh <tag> <public-key>"
tag=$1
[ -f "$2" ] || die "no public key at $2"
public=$(realpath "$2")
here=$(dirname "$(realpath "${BASH_SOURCE[0]}")")
# shellcheck source=scripts/release/assets.sh
. "$here/assets.sh"
for program in git gh minisign sha256sum; do
  command -v "$program" >/dev/null || die "$program is not installed"
done

git fetch --quiet origin '+refs/heads/main:refs/remotes/origin/main' "+refs/tags/$tag:refs/tags/$tag"
"$here/check-tag.sh" "$tag"

# The rest runs in a temporary folder, where `gh` cannot tell the repository by itself.
GH_REPO=$(gh repo view --json nameWithOwner --jq .nameWithOwner) || die "gh does not find the repository"
export GH_REPO
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cd "$work"
check_draft "$tag" signed

# `-H`: no legacy signature, which the binaries refuse. `-Q` prints the trusted comment alone.
comment=$(minisign -V -H -Q -p "$public" -m checksums.txt -x checksums.txt.minisig) ||
  die "the signature of $tag does not match $2: not published"
[ "$comment" = "spillway $tag" ] || die "the signature is for '$comment', not $tag: not published"

gh release edit "$tag" --draft=false
echo "Published: $tag"
