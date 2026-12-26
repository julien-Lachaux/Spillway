#!/usr/bin/env bash
# On the operator's workstation: check the draft release of a tag, sign its checksums.txt with
# minisign and upload the signature. It does not publish: it prints the command that does.
# Run from a clone of Spillway, with `gh` logged in. See docs/en/releases.md.
# usage: sign.sh <tag> <secret-key> <public-key>
set -euo pipefail

die() { echo "sign: $*" >&2; exit 1; }

[ $# -eq 3 ] || die "usage: sign.sh <tag> <secret-key> <public-key>"
tag=$1
[ -f "$2" ] || die "no secret key at $2"
[ -f "$3" ] || die "no public key at $3"
key=$(realpath "$2")
public=$(realpath "$3")
here=$(dirname "$(realpath "${BASH_SOURCE[0]}")")
# shellcheck source=scripts/release/assets.sh
. "$here/assets.sh"
for program in git gh minisign sha256sum; do
  command -v "$program" >/dev/null || die "$program is not installed"
done

# Checked here too: the workflow that ran is the one of the tagged commit.
git fetch --quiet origin '+refs/heads/main:refs/remotes/origin/main' "+refs/tags/$tag:refs/tags/$tag"
"$here/check-tag.sh" "$tag"

# The rest runs in a temporary folder, where `gh` cannot tell the repository by itself.
GH_REPO=$(gh repo view --json nameWithOwner --jq .nameWithOwner) || die "gh does not find the repository"
export GH_REPO
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cd "$work"
check_draft "$tag"

echo
cat checksums.txt
echo
echo "Compare these lines with the log of the 'release build' job of $tag."
read -r -p "Type $tag to sign them: " answer || answer=
[ "$answer" = "$tag" ] || die "not signed"

# `self-update` wants the version as a word of the trusted comment, and a prehashed signature.
# `-x`: with an SLH-DSA key, minisign 2 would name the signature checksums.txt.minisig2.
signature=checksums.txt.minisig
minisign -S -H -s "$key" -m checksums.txt -x "$signature" -t "spillway $tag"
minisign -V -p "$public" -m checksums.txt -x "$signature" || die "the signature does not match $3: wrong key"
gh release upload "$tag" "$signature" --clobber

echo
echo "Signed. Publish with:  $here/publish.sh $tag $public"
