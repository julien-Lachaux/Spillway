# The files of a release, besides checksums.txt and its signature. Sourced by the other scripts.
# shellcheck shell=bash disable=SC2034
# The Linux binaries, named as `--version` names them: CI runs them to check the tag.
binaries=(spillway spillway-env spillway-orchestrator spillway-project spillway-log)
# The desktop application, built on Windows (docs/desktop.md): listed, not run.
desktop=(spillway-desktop-x86_64-pc-windows-msvc.exe spillway-desktop-aarch64-pc-windows-msvc.exe)
assets=("${binaries[@]}" "${desktop[@]}")
