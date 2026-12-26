#!/usr/bin/env bash
# Verify rootless Podman, swap and per-container limits on the Spillway VPS.
# Run from a client machine on the Tailnet:
#
#   SPILLWAY_HOST=dev-server-1 ./verify-podman.sh
set -uo pipefail

# Settings helper: next to this script when it was copied alone, else in the repo or installed.
for SETTINGS_LIB in "$(dirname "${BASH_SOURCE[0]}")"/{.,../bin}/spillway-settings.sh /usr/local/bin/spillway-settings; do
  [[ ! -r "$SETTINGS_LIB" ]] || break
done
# shellcheck source=../bin/spillway-settings.sh
. "$SETTINGS_LIB" || { echo "ERROR: copy bin/spillway-settings.sh next to this script" >&2; exit 1; }
adopt_former SPILLWAY_HOST SPILLWAY_TEST_IMAGE SPILLWAY_MIN_SWAP_GB

HOST="${SPILLWAY_HOST:?set SPILLWAY_HOST to the SSH host of the environment, e.g. dev-server-1}"
SPILLWAY_TEST_IMAGE="${SPILLWAY_TEST_IMAGE:-docker.io/library/alpine:3.22}"
SPILLWAY_MIN_SWAP_GB="${SPILLWAY_MIN_SWAP_GB:-4}"

fails=0
check() {
  local desc=$1; shift
  if "$@" &>/dev/null; then printf 'PASS  %s\n' "$desc"
  else printf 'FAIL  %s\n' "$desc"; fails=$((fails + 1)); fi
}
remote() { ssh -o BatchMode=yes -o ConnectTimeout=10 "$HOST" "$@"; }
info_is() { # go-template, expected value
  [[ "$(remote "podman info --format '$1'")" == "$2" ]]
}

echo "== Podman"
check "podman major version >= 5"          remote 'test "$(podman version --format "{{.Client.Version}}" | cut -d. -f1)" -ge 5'
check "runs rootless"                      info_is '{{.Host.Security.Rootless}}' true
check "cgroup v2"                          info_is '{{.Host.CgroupsVersion}}' v2
check "systemd cgroup manager"             info_is '{{.Host.CgroupManager}}' systemd
check "netavark network backend"           info_is '{{.Host.NetworkBackend}}' netavark
check "subordinate UID range mapped"       remote 'test "$(podman unshare cat /proc/self/uid_map | wc -l)" -ge 2'

echo "== Swap"
check "swap >= ${SPILLWAY_MIN_SWAP_GB}G active"      remote "awk 'NR > 1 { total += \$3 } END { exit !(total >= $SPILLWAY_MIN_SWAP_GB * 1024 * 1024 - 1024) }' /proc/swaps"

echo "== Limits (pulls $SPILLWAY_TEST_IMAGE once)"
remote "podman pull -q $SPILLWAY_TEST_IMAGE" >/dev/null || echo "WARN  image pull failed, limit checks will fail"

check "CPU limit applied (--cpus 0.5)" \
  remote "test \"\$(podman run --rm --cpus 0.5 $SPILLWAY_TEST_IMAGE cat /sys/fs/cgroup/cpu.max)\" = '50000 100000'"

check "pids limit applied (--pids-limit 64)" \
  remote "test \"\$(podman run --rm --pids-limit 64 $SPILLWAY_TEST_IMAGE cat /sys/fs/cgroup/pids.max)\" = 64"

# Allocate ~200 MB in a 64 MB container without swap: the kernel must kill it.
oom_killed() {
  remote "podman rm -f spillway-oom-test >/dev/null 2>&1
    podman run --name spillway-oom-test --memory 64m --memory-swap 64m $SPILLWAY_TEST_IMAGE \
      sh -c 'head -c 200m /dev/zero | tail' >/dev/null 2>&1
    state=\$(podman inspect -f '{{.State.OOMKilled}}' spillway-oom-test)
    podman rm -f spillway-oom-test >/dev/null 2>&1
    test \"\$state\" = true"
}
check "memory limit enforced (OOM kill)"   oom_killed
check "host still responsive after OOM"    remote true

echo
if (( fails > 0 )); then echo "$fails check(s) failed"; exit 1; fi
echo "All checks passed"
