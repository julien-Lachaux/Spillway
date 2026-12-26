#!/usr/bin/env bash
# Configure Git for spillway-agent so that every commit carries the identity
# printed by spillway-git-identity (operator + Spillway Agent + model).
#
#   - no global user.name: the name must come from spillway-git-identity;
#   - user.useConfigOnly: Git refuses to guess, so a commit without it fails;
#   - e-mail chosen per forge from the repo's remote: a dedicated address on your
#     own domain (spillway-agent@<domain>, a mail alias), added as a verified
#     secondary e-mail on GitHub and GitLab so commits are linked to your accounts
#     without exposing your personal address. Forge noreply addresses also work.
#
# Run as spillway-agent, through `spillway-env setup` or alone:
#   SPILLWAY_GITHUB_EMAIL=spillway-agent@<domain> \
#   SPILLWAY_GITLAB_EMAIL=spillway-agent@<domain> bash git-identity-setup.sh
set -euo pipefail

# Settings helper: next to this script when it was copied alone, else in the repo or installed.
for SETTINGS_LIB in "$(dirname "${BASH_SOURCE[0]}")"/{.,../bin}/spillway-settings.sh /usr/local/bin/spillway-settings; do
  [[ ! -r "$SETTINGS_LIB" ]] || break
done
# shellcheck source=../bin/spillway-settings.sh
. "$SETTINGS_LIB" || { echo "ERROR: copy bin/spillway-settings.sh next to this script" >&2; exit 1; }
adopt_former SPILLWAY_GITHUB_EMAIL SPILLWAY_GITLAB_EMAIL

SPILLWAY_GITHUB_EMAIL="${SPILLWAY_GITHUB_EMAIL:?GitHub noreply e-mail (GitHub > Settings > Emails)}"
SPILLWAY_GITLAB_EMAIL="${SPILLWAY_GITLAB_EMAIL:?GitLab noreply e-mail (GitLab > Preferences > Profile > Commit email)}"
CONF_DIR="$HOME/.config/git"

die() { printf 'ERROR: %s\n' "$*" >&2; exit 1; }
# SPILLWAY_ALLOW_ROOT=1 only for the test suite (throwaway HOME, CI running as root).
[[ $EUID -ne 0 || "${SPILLWAY_ALLOW_ROOT:-}" == 1 ]] || die "run as the agent user, not root"
for e in "$SPILLWAY_GITHUB_EMAIL" "$SPILLWAY_GITLAB_EMAIL"; do
  [[ "$e" =~ ^[A-Za-z0-9._+-]+@[A-Za-z0-9.-]+$ ]] || die "invalid e-mail: $e"
done

install -d -m 700 "$CONF_DIR"
printf '# Managed by git-identity-setup.sh\n[user]\n\temail = %s\n' "$SPILLWAY_GITHUB_EMAIL" > "$CONF_DIR/github.gitconfig"
printf '# Managed by git-identity-setup.sh\n[user]\n\temail = %s\n' "$SPILLWAY_GITLAB_EMAIL" > "$CONF_DIR/gitlab.gitconfig"

git config --global user.useConfigOnly true
git config --global --unset-all user.name  2>/dev/null || true
git config --global --unset-all user.email 2>/dev/null || true

# Remotes created by repo-add (git@github-<alias>:owner/repo.git) and plain URLs.
# In these patterns `*` stops at "/" and `/**` spans the rest of the path.
set_include() { # pattern file
  git config --global --replace-all "includeIf.hasconfig:remote.*.url:$1.path" "$2"
}
set_include 'git@github-*:*/**'       "$CONF_DIR/github.gitconfig"
set_include 'git@github.com:*/**'     "$CONF_DIR/github.gitconfig"
set_include 'https://github.com/**'   "$CONF_DIR/github.gitconfig"
set_include 'git@gitlab-*:*/**'       "$CONF_DIR/gitlab.gitconfig"
set_include 'git@gitlab.com:*/**'     "$CONF_DIR/gitlab.gitconfig"
set_include 'https://gitlab.com/**'   "$CONF_DIR/gitlab.gitconfig"

echo "Git identity configured. In each agent or manual session, before committing:"
echo '  eval "$(spillway-git-identity <provider/model@version>)"   # or --human'
