#!/usr/bin/env bash
# run-as: root
# 0001-baseline: no-op. Layout version 1 is the 2026-12-10 layout (~/repos,
# ~/worktrees, ~/briefs). spillway-update writes it on machines that already had
# agent projects when the versioned tooling was first installed; fresh machines
# start at the latest version.
#
# Frozen: a released migration is never edited, fix forward with a new one.
set -euo pipefail

case "${1:-}" in
  plan)  : ;; # nothing to plan
  check) : ;; # no preconditions
  apply) printf 'noop: layout v1 baseline\n' ;;
  *) echo "usage: $0 plan|check|apply" >&2; exit 2 ;;
esac
