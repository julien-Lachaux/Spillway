#!/usr/bin/env bash
# Refuse a release tag that is not a version, whose commit is not on `main`, or that has no release
# notes.
# usage: check-tag.sh <tag> [main-ref]
set -euo pipefail

die() { echo "check-tag: $*" >&2; exit 1; }

[ $# -ge 1 ] || die "usage: check-tag.sh <tag> [main-ref]"
tag=$1
main=${2:-refs/remotes/origin/main}

number='(0|[1-9][0-9]*)'
[[ $tag =~ ^v$number\.$number\.$number(-[0-9A-Za-z.-]+)?$ ]] ||
  die "'$tag' is not a release tag (vX.Y.Z or vX.Y.Z-suffix)"
commit=$(git rev-parse --verify --quiet "refs/tags/$tag^{commit}") || die "no tag $tag here"
git rev-parse --verify --quiet "$main^{commit}" >/dev/null || die "no $main here"
git merge-base --is-ancestor "$commit" "$main" || die "the commit of $tag is not on main"
git cat-file -e "$commit:docs/release-notes/$tag.md" 2>/dev/null ||
  die "no docs/release-notes/$tag.md in the commit of $tag"
