#!/usr/bin/env bash
# Build the documentation site: one mdBook book per language, and a page to choose one.
# usage: build.sh [output-directory]      (default: target/docs/site)
# DOCS_REF: the branch or tag that links to the sources lead to (default: main).
# DESIGN_SYSTEM: the folder made by design-system.sh, to put it in the site (default: left out).
set -euo pipefail

root=$(realpath "$(dirname "$(realpath "${BASH_SOURCE[0]}")")/../..")
out=${1:-$root/target/docs/site}
sources=https://github.com/julien-Lachaux/Spillway/blob/${DOCS_REF:-main}
brand=$root/crates/spillway/ui/src/assets
command -v mdbook >/dev/null || { echo "build: mdbook is not installed" >&2; exit 1; }

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
for language in en fr; do
  mkdir "$work/$language"
  cp "$root/scripts/docs/site/$language.toml" "$work/$language/book.toml"
  cp -r "$root/docs/$language" "$work/$language/src"
  cp "$root/scripts/docs/site/contrast.css" "$work/$language/"
  mkdir "$work/$language/theme"
  cp "$brand/favicon.svg" "$work/$language/theme/"
  # A link out of docs/ leads to the repository: ../../ from a page, one more from guide/.
  find "$work/$language/src" -maxdepth 1 -name '*.md' -exec sed -i "s#](\.\./\.\./#]($sources/#g" {} +
  find "$work/$language/src" -mindepth 2 -name '*.md' -exec sed -i "s#](\.\./\.\./\.\./#]($sources/#g" {} +
  # mdBook names the page of a README index.html, but not in a link to another book.
  sed -i 's#](\.\./\(en\|fr\)/README\.md)#](../\1/index.html)#' "$work/$language/src/README.md"
  mdbook build "$work/$language" --dest-dir "$work/site/$language"
done
cp "$root/scripts/docs/site/index.html" "$brand"/{favicon,logotype-on-light,logotype-on-dark}.svg "$work/site/"
if [ -n "${DESIGN_SYSTEM:-}" ]; then
  cp -R "$DESIGN_SYSTEM" "$work/site/design-system"
else
  sed -i '/design-system/d' "$work/site/index.html"
fi
rm -rf "$out"
mkdir -p "$(dirname "$out")"
cp -r "$work/site" "$out"
echo "documentation site: $out"
