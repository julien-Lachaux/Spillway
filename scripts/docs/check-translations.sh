#!/usr/bin/env bash
# Check that every documentation page exists in English and in French, and that the French page
# translates the current English one: its last line holds the fingerprint of that English page.
# README.md and README.fr.md, beside the docs directory, are checked the same way.
# Anything outside en/ and fr/ is left alone: docs/release-notes/ is the text of the releases.
# usage: check-translations.sh [--stamp <page>...] [docs-directory]
#   --stamp <page>...   write the fingerprint, once the French page is up to date ("install.md",
#                       "guide/start.md", or "../README.md" for the one of the repository);
#                       ends at the first argument that is a directory
set -euo pipefail

die() { echo "check-translations: $*" >&2; exit 2; }
root=$(dirname "$(realpath "${BASH_SOURCE[0]}")")/../..

pages=()
stamp=false
docs=$root/docs
if [ "${1:-}" = --stamp ]; then
  stamp=true
  shift
  while [ $# -gt 0 ] && [ ! -d "$1" ]; do pages+=("$1"); shift; done
  [ ${#pages[@]} -gt 0 ] || die "--stamp needs a page"
fi
[ $# -le 1 ] || die "usage: check-translations.sh [--stamp <page>...] [docs-directory]"
[ $# -eq 0 ] || docs=$1
cd "$docs" || exit 2
[ -d en ] && [ -d fr ] || die "no en/ and fr/ in $docs"

mark='<!-- translates: '
# The files of a page.
english() { [ "$1" = ../README.md ] && echo ../README.md || echo "en/$1"; }
french() { [ "$1" = ../README.md ] && echo ../README.fr.md || echo "fr/$1"; }
# The Git blob of the English page: `git diff <old> <new>` shows what to translate.
fingerprint() { git hash-object --no-filters -- "$(english "$1")"; }
stamped() { sed -n "\$s/^${mark}\([0-9a-f]*\) -->\$/\1/p" "$(french "$1")"; }

if $stamp; then
  for page in "${pages[@]}"; do
    to=$(french "$page")
    [ -f "$(english "$page")" ] && [ -f "$to" ] || die "$page is not in both languages"
    sed -i "/^${mark}[0-9a-f]* -->\$/d" "$to"
    printf '%s%s -->\n' "$mark" "$(fingerprint "$page")" >>"$to"
  done
  exit 0
fi

problems=0
problem() { echo "$*"; problems=$((problems + 1)); }
list() { (cd "$1" && find . -name '*.md' -printf '%P\n' | LC_ALL=C sort); }
# What a translation keeps: the levels of the headings, and the code blocks to the letter.
shape() {
  awk '/^ *```/ { code = !code; print; next }
       code { print; next }
       /^#+ / { print length($1) }' "$1"
}
targets() { sed -n 's/.*](\([^)]*\)).*/\1/p; s/^#.*/part/p' "$1/SUMMARY.md"; }
# The link to the other language, from the folder of the page.
other() {
  local up=../ rest=$2
  while [[ $rest == */* ]]; do up+=../ rest=${rest#*/}; done
  echo "($up$1/$2)"
}

# The French page follows the English one.
same() {
  local page=$1 from to now was
  from=$(realpath -m --relative-to=.. "$(english "$page")")
  to=$(realpath -m --relative-to=.. "$(french "$page")")
  [ "$(shape "$(english "$page")")" = "$(shape "$(french "$page")")" ] ||
    problem "$to: not the same headings or code blocks as $from"
  now=$(fingerprint "$page")
  was=$(stamped "$page")
  [ "$was" = "$now" ] || problem "$to: out of date, $from changed" \
    "(git diff ${was:-<none>} $now). Translate the change, then:" \
    "scripts/docs/check-translations.sh --stamp $page"
}

while read -r page; do
  problem "docs/fr/$page: missing, docs/en/$page is not translated"
done < <(comm -23 <(list en) <(list fr))
while read -r page; do
  problem "docs/en/$page: missing, docs/fr/$page translates nothing"
done < <(comm -13 <(list en) <(list fr))

while read -r page; do
  if [ "$page" = SUMMARY.md ]; then
    [ "$(targets en)" = "$(targets fr)" ] ||
      problem "docs/fr/SUMMARY.md: not the same pages, in the same order, as docs/en/SUMMARY.md"
    continue
  fi
  [ "$(sed -n 3p "en/$page")" = "[Français]$(other fr "$page")" ] ||
    problem "docs/en/$page: line 3 must be [Français]$(other fr "$page")"
  [ "$(sed -n 3p "fr/$page")" = "[English]$(other en "$page")" ] ||
    problem "docs/fr/$page: line 3 must be [English]$(other en "$page")"
  grep -qF "]($page)" en/SUMMARY.md || problem "docs/en/$page: not in SUMMARY.md"
  same "$page"
done < <(comm -12 <(list en) <(list fr))
[ ! -f ../README.md ] || [ ! -f ../README.fr.md ] || same ../README.md

if [ "$problems" -gt 0 ]; then
  echo "check-translations: $problems problem(s)" >&2
  exit 1
fi
echo "documentation: every page is up to date in English and in French"
