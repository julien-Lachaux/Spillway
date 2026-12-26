#!/usr/bin/env bash
# Check the built site: every link to a page, a section or a file of the site has a target, and
# nothing is loaded from another site.
# usage: check-links.sh <site-directory>
set -euo pipefail

[ $# -eq 1 ] && [ -d "$1" ] || { echo "usage: check-links.sh <site-directory>" >&2; exit 2; }
cd "$1"

problems=0
problem() { echo "$*"; problems=$((problems + 1)); }

while read -r file; do
  # The page that gathers the whole book for printing repeats the others.
  while read -r link; do
    case $link in
      http://* | https://* | mailto:*) continue ;;
    esac
    path=${link%%#*}
    anchor=
    [[ $link != *'#'* ]] || anchor=${link#*#}
    target=$file
    [ -z "$path" ] || target=$(realpath -m --relative-to=. "$(dirname "$file")/$path")
    [ ! -d "$target" ] || target=$target/index.html
    if [ ! -f "$target" ]; then
      problem "$file: $link leads to no file"
    elif [ -n "$anchor" ] && ! grep -qF "id=\"$anchor\"" "$target"; then
      problem "$file: $link leads to no section"
    fi
  done < <(grep -oE '<a [^>]*href="[^"]*"' "$file" | sed 's/.*href="//; s/"$//' | sort -u)
  while read -r loaded; do
    problem "$file: loads $loaded"
  done < <(grep -oE '(<(script|img|iframe)[^>]* src|<link[^>]* href)="(https?:)?//[^"]*"' "$file" || true)
done < <(find . -name '*.html' ! -name print.html ! -name toc.html ! -name 404.html -printf '%P\n')

if [ "$problems" -gt 0 ]; then
  echo "check-links: $problems problem(s)" >&2
  exit 1
fi
echo "documentation site: every internal link has a target"
