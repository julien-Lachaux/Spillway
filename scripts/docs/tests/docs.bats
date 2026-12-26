#!/usr/bin/env bats
# The checks of the documentation, on small throwaway folders.

setup() {
  scripts=$BATS_TEST_DIRNAME/..
  docs=$BATS_TEST_TMPDIR/docs
  mkdir -p "$docs/en/guide" "$docs/fr/guide"
  printf '%s\n' '# Summary' '- [Install](install.md)' '- [Start](guide/start.md)' >"$docs/en/SUMMARY.md"
  printf '%s\n' '# Sommaire' '- [Installer](install.md)' '- [Démarrer](guide/start.md)' >"$docs/fr/SUMMARY.md"
  page en install.md '# Install' '[Français](../fr/install.md)'
  page fr install.md '# Installer' '[English](../en/install.md)'
  page en guide/start.md '# Start' '[Français](../../fr/guide/start.md)'
  page fr guide/start.md '# Démarrer' '[English](../../en/guide/start.md)'
  stamp install.md guide/start.md
}

page() { printf '%s\n\n%s\n\n## Part\n\n```bash\nrun it # yes\n```\n' "$3" "$4" >"$docs/$1/$2"; }
stamp() { "$scripts/check-translations.sh" --stamp "$@" "$docs"; }
check() { run "$scripts/check-translations.sh" "$docs"; }

@test "the documentation of the repository is up to date in both languages" {
  run "$scripts/check-translations.sh"
  echo "$output"
  [ "$status" -eq 0 ]
}

@test "two complete languages pass" {
  check
  [ "$status" -eq 0 ]
}

@test "release notes stay in one language, outside en/ and fr/" {
  mkdir "$docs/release-notes"
  echo '# v0.1.0' >"$docs/release-notes/v0.1.0.md"
  check
  echo "$output"
  [ "$status" -eq 0 ]
  [[ $output != *release-notes* ]]
}

@test "a page missing in a language is named" {
  rm "$docs/fr/install.md" "$docs/en/guide/start.md"
  check
  [ "$status" -eq 1 ]
  [[ $output == *"docs/fr/install.md: missing"* ]]
  [[ $output == *"docs/en/guide/start.md: missing"* ]]
}

@test "a change of the English page alone is refused until the translation is stamped" {
  echo 'More.' >>"$docs/en/install.md"
  check
  [ "$status" -eq 1 ]
  [[ $output == *"docs/fr/install.md: out of date"* ]]
  [[ $output != *"start.md"* ]]
  stamp install.md
  check
  [ "$status" -eq 0 ]
  [ "$(grep -c translates: "$docs/fr/install.md")" -eq 1 ]
}

@test "a page never stamped is out of date" {
  sed -i '$d' "$docs/fr/install.md"
  check
  [ "$status" -eq 1 ]
  [[ $output == *"docs/fr/install.md: out of date"* ]]
}

@test "other headings, or a changed command, are refused" {
  sed -i 's/^## Part/### Part/' "$docs/fr/install.md"
  sed -i 's/run it/lancer/' "$docs/fr/guide/start.md"
  check
  [ "$status" -eq 1 ]
  [[ $output == *"docs/fr/install.md: not the same headings"* ]]
  [[ $output == *"docs/fr/guide/start.md: not the same headings or code"* ]]
}

@test "the link to the other language is required" {
  sed -i 3d "$docs/fr/guide/start.md"
  check
  [ "$status" -eq 1 ]
  [[ $output == *"line 3 must be [English](../../en/guide/start.md)"* ]]
}

@test "summaries that differ, or a page left out of them, are refused" {
  sed -i '$d' "$docs/en/SUMMARY.md"
  check
  [ "$status" -eq 1 ]
  [[ $output == *"docs/fr/SUMMARY.md: not the same pages"* ]]
  [[ $output == *"docs/en/guide/start.md: not in SUMMARY.md"* ]]
}

@test "the built site: a missing page, a missing section and a remote script are refused" {
  site=$BATS_TEST_TMPDIR/site
  mkdir "$site"
  echo '<h1 id="clé">A</h1><a href="b.html#clé">b</a><a href="https://example.com/x">x</a>' >"$site/a.html"
  echo '<h2 id="clé">B</h2><a href="a.html">a</a>' >"$site/b.html"
  run "$scripts/check-links.sh" "$site"
  echo "$output"
  [ "$status" -eq 0 ]
  echo '<a href="b.html#no">b</a><a href="c.html">c</a><script src="https://example.com/x.js"></script>' >>"$site/a.html"
  run "$scripts/check-links.sh" "$site"
  [ "$status" -eq 1 ]
  [[ $output == *"b.html#no leads to no section"* ]]
  [[ $output == *"c.html leads to no file"* ]]
  [[ $output == *"loads <script src="* ]]
}
