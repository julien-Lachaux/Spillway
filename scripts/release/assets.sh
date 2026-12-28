# The files of a release, besides checksums.txt and its signature, and the checks of a draft that
# signing and publishing share. Sourced by the other scripts.
# shellcheck shell=bash disable=SC2034
# The Linux binaries, named as `--version` names them: CI runs them to check the tag.
binaries=(spillway spillway-env spillway-orchestrator spillway-project spillway-log)
# Built and checked on their own systems by the `release native` job, only listed here: the same
# binaries for ARM64 Linux, what a Windows workstation runs (docs/en/desktop.md), and the desktop
# application of every system.
native=("${binaries[@]/%/-aarch64-unknown-linux-gnu}")
windows=(spillway spillway-project)
for target in x86_64-pc-windows-msvc aarch64-pc-windows-msvc; do
  native+=("${windows[@]/%/-$target.exe}" "spillway-desktop-$target.exe")
done
native+=(spillway-desktop spillway-desktop-aarch64-unknown-linux-gnu)
# The licences of the dependencies (licences.ts), written by the `dependency-audit` job.
licences=THIRD-PARTY-LICENSES.txt
assets=("${binaries[@]}" "${native[@]}" "$licences")

# check_draft <tag> [signed]: download the draft release of the tag into the current folder and
# check it: exactly the files of a release, which match checksums.txt. With `signed`, the signature
# must be there too; without, one left by an earlier run is dropped. The caller defines `die`.
check_draft() {
  local tag=$1 signed=${2:-} draft files expected
  draft=$(gh release view "$tag" --json isDraft --jq .isDraft) || die "no release of $tag"
  [ "$draft" = true ] || die "the release of $tag is not a draft"
  gh release download "$tag" --dir .
  if [ "$signed" = signed ]; then
    [ -f checksums.txt.minisig ] || die "$tag is not signed: run sign.sh first"
  else
    rm -f checksums.txt.minisig
  fi
  expected=$(printf '%s\n' "${assets[@]}" | sort)
  files=$(find . -type f ! -name checksums.txt ! -name checksums.txt.minisig -printf '%f\n' | sort)
  [ -f checksums.txt ] && [ "$files" = "$expected" ] ||
    die "the draft does not hold exactly the files of a release and checksums.txt"
  [ "$(awk '{print $2}' checksums.txt | sort)" = "$expected" ] ||
    die "checksums.txt does not list exactly the files of a release"
  sha256sum --check --strict checksums.txt
}
