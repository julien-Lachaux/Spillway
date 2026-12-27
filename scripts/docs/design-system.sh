#!/usr/bin/env bash
# Build Storybook once for each version of the design system, from the history of Git, and a page to
# choose one. A version is shown as it was last; one from before Storybook is left out.
# usage: design-system.sh [output-directory]      (default: target/docs/design-system)
# A shallow clone gives the versions of the commits it has. Runs npm: never with a secret at hand.
set -euo pipefail

root=$(realpath "$(dirname "$(realpath "${BASH_SOURCE[0]}")")/../..")
out=$(realpath -m "${1:-$root/target/docs/design-system}")
view=crates/spillway/ui
tokens=$view/design-system/spillway.tokens.json

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir "$work/site"

# The version becomes the name of a folder and a text of the page.
version_at() {
  git -C "$root" show "$1:$tokens" 2>/dev/null |
    node -p 'JSON.parse(require("fs").readFileSync(0, "utf8")).$extensions.spillway.version' 2>/dev/null |
    grep -xE '[0-9]+\.[0-9]+\.[0-9]+' || true
}

declare -A commits=()
while read -r commit; do
  version=$(version_at "$commit")
  if [ -n "$version" ] && [ -z "${commits[$version]:-}" ]; then commits[$version]=$commit; fi
done < <(git -C "$root" rev-parse HEAD && git -C "$root" rev-list --topo-order HEAD -- "$view")

links=
while read -r version; do
  [ -n "$version" ] || continue
  commit=${commits[$version]}
  if ! git -C "$root" show "$commit:$view/package.json" | grep '"storybook:build"' >/dev/null; then
    echo "design system $version: no Storybook, left out"
    continue
  fi
  echo "design system $version: ${commit:0:12}"
  source=$work/$version
  mkdir "$source"
  # The guide (docs/) is part of the view.
  git -C "$root" archive "$commit" "$view" docs | tar -x -C "$source"
  (
    cd "$source/$view"
    npm ci --ignore-scripts --no-audit
    npm run storybook:build
  ) >"$work/log" 2>&1 || { cat "$work/log" >&2; exit 1; }
  mv "$source/$view/storybook-static" "$work/site/$version"
  rm -rf "$source"
  links+="<li><a href=\"$version/index.html\">Version $version</a></li>"$'\n'
done < <(printf '%s\n' "${!commits[@]}" | sort -rV)
[ -n "$links" ] || { echo "design-system: no version with a Storybook" >&2; exit 1; }

while IFS= read -r line; do
  if [ "$line" = '<!-- versions -->' ]; then printf '%s' "$links"; else printf '%s\n' "$line"; fi
done <"$root/scripts/docs/site/design-system.html" >"$work/site/index.html"
rm -rf "$out"
mkdir -p "$(dirname "$out")"
cp -R "$work/site" "$out"
echo "design system: $out"
