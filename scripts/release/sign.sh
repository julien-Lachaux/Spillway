#!/usr/bin/env bash
# On the operator's workstation: check the draft release of a tag, sign its checksums.txt with
# minisign and upload the signature. It does not publish: it prints the command that does.
# Run from a clone of Spillway, with `gh` logged in. See docs/releases.md.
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

draft=$(gh release view "$tag" --json isDraft --jq .isDraft) || die "no release of $tag"
[ "$draft" = true ] || die "the release of $tag is not a draft"

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
gh release download "$tag" --dir "$work"
cd "$work"
rm -f checksums.txt.minisig # left by an earlier run

expected=$(printf '%s\n' "${assets[@]}" | sort)
[ "$(find . -type f ! -name checksums.txt -printf '%f\n' | sort)" = "$expected" ] ||
  die "the draft does not hold exactly the files of a release and checksums.txt"
[ "$(awk '{print $2}' checksums.txt | sort)" = "$expected" ] ||
  die "checksums.txt does not list exactly the files of a release"
sha256sum --check --strict checksums.txt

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
echo "Signed. Publish with:  gh release edit $tag --draft=false"
