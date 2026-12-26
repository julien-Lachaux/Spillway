#!/usr/bin/env bats
# The README's commands that bring files to root, run on throwaway folders.

setup() {
  local repo="$BATS_TEST_TMPDIR/repo"
  mkdir -p "$repo/scripts/vps-dev-setup/vps" "$BATS_TEST_TMPDIR/root" "$BATS_TEST_TMPDIR/home"
  echo 'echo released' > "$repo/scripts/vps-dev-setup/vps/podman-setup.sh"
  tar -cf "$BATS_TEST_TMPDIR/home/spillway-tools.tar" -C "$repo" scripts
  HASH=$(sha256sum "$BATS_TEST_TMPDIR/home/spillway-tools.tar" | cut -d' ' -f1)
}

# take_files <hash>: run the block that follows the marker, then print where it ended up
take_files() {
  local block
  block=$(sed -n '/<!-- root-files -->/,/^```$/p' "$BATS_TEST_DIRNAME/../README.md" | sed '1,/^```bash$/d; /^```$/d')
  [[ -n "$block" ]] || return 99
  block=${block//\/root\//$BATS_TEST_TMPDIR/root/}
  block=${block//\/home\/spillway-operator\//$BATS_TEST_TMPDIR/home/}
  block=${block//<hash>/$1}
  cd "$BATS_TEST_TMPDIR" && bash -c "$block"$'\n''pwd'
}

@test "root files: the archive is checked, then unpacked in a folder of root's" {
  run take_files "$HASH"
  [ "$status" -eq 0 ]
  local dir=${lines[-1]}
  [[ "$dir" == "$BATS_TEST_TMPDIR/root/spillway-setup."*/scripts/vps-dev-setup ]]
  [ "$(stat -c %a "${dir%/scripts/vps-dev-setup}")" = 700 ]
  [ "$(cat "$dir/vps/podman-setup.sh")" = 'echo released' ]
}

@test "root files: an archive that does not match the hash is not unpacked" {
  echo tampered >> "$BATS_TEST_TMPDIR/home/spillway-tools.tar"
  run take_files "$HASH"
  [ "$status" -ne 99 ]
  [ "${lines[-1]}" = "$BATS_TEST_TMPDIR" ]
  run find "$BATS_TEST_TMPDIR/root" -name podman-setup.sh
  [ -z "$output" ]
}
