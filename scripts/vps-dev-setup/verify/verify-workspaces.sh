#!/usr/bin/env bash
# End-to-end test of spillway-env on the VPS, with a throwaway demo project that
# has its own PostgreSQL per workspace. Run as spillway-agent ON the environment:
#
#   spillway-env setup --check      (or: bash verify-workspaces.sh)
#
# Two workspaces in parallel -> both reachable over HTTPS with the wildcard cert ->
# their databases are independent -> down -> nothing left behind.
set -uo pipefail

# Settings helper: next to this script when it was copied alone, else in the repo or installed.
for SETTINGS_LIB in "$(dirname "${BASH_SOURCE[0]}")"/{.,../bin}/spillway-settings.sh /usr/local/bin/spillway-settings; do
  [[ ! -r "$SETTINGS_LIB" ]] || break
done
# shellcheck source=../bin/spillway-settings.sh
. "$SETTINGS_LIB" || { echo "ERROR: copy bin/spillway-settings.sh next to this script" >&2; exit 1; }
adopt_former SPILLWAY_LIMITS_FILE SPILLWAY_DEV_DOMAIN

SPILLWAY_LIMITS_FILE="${SPILLWAY_LIMITS_FILE:-/etc/spillway/environment.conf}"
[[ -n "${SPILLWAY_DEV_DOMAIN:-}" ]] || conf_warn "$SPILLWAY_LIMITS_FILE" SPILLWAY_DEV_DOMAIN
SPILLWAY_DEV_DOMAIN="${SPILLWAY_DEV_DOMAIN:-$(conf_raw "$SPILLWAY_LIMITS_FILE" SPILLWAY_DEV_DOMAIN)}"
SPILLWAY_DEV_DOMAIN="${SPILLWAY_DEV_DOMAIN:?set SPILLWAY_DEV_DOMAIN in $SPILLWAY_LIMITS_FILE to the dev domain, e.g. dev.example.com}"
SPILLWAY_ENV="${SPILLWAY_ENV:-spillway-env}"
PG_IMAGE="docker.io/library/postgres:16-alpine"
WEB_IMAGE="docker.io/traefik/whoami:latest"
# The check never writes into the real root: SPILLWAY_ROOT defaults to a throwaway
# mktemp -d, and the demo project lives at $SPILLWAY_ROOT/spillway-demo/repo.
CREATED_ROOT=0
if [[ -z "${SPILLWAY_ROOT:-}" ]]; then
  SPILLWAY_ROOT=$(mktemp -d)
  CREATED_ROOT=1
fi
export SPILLWAY_ROOT
DEMO="$SPILLWAY_ROOT/spillway-demo/repo"
# Options of the one-off probe container.
LIMITS=(--cpus 1 --memory 128m --memory-swap 128m --pids-limit 64 --cap-drop=ALL --security-opt=no-new-privileges)
BRANCH_A="check/ws-a"
BRANCH_B="check/ws-b"

fails=0
check() {
  local desc=$1; shift
  if "$@" &>/dev/null; then printf 'PASS  %s\n' "$desc"
  else printf 'FAIL  %s\n' "$desc"; fails=$((fails + 1)); fi
}
not() { ! "$@"; }
https_ok() { curl -fsS --max-time 10 --resolve "$1.$SPILLWAY_DEV_DOMAIN:443:127.0.0.1" "https://$1.$SPILLWAY_DEV_DOMAIN/" | grep -q '^Hostname:'; }
psql_in() { podman exec "ws-$1-db" psql -U demo -d demo -tAc "$2"; }
no_leftovers() {
  [[ -z "$(podman ps -aq --filter "name=^ws-$1-")" ]] \
    && [[ -z "$(podman volume ls -q --filter "name=^ws-$1-")" ]] \
    && [[ ! -e "$HOME/.config/spillway/traefik/routes/ws-$1.yml" ]] \
    && [[ ! -d "$SPILLWAY_ROOT/spillway-demo/worktrees/$1" ]]
}

# --- Demo project: hook that follows the spillway-env contract ----------------
mkdir -p "$DEMO/.spillway"
cat > "$DEMO/.spillway/workspace.sh" <<EOF
#!/usr/bin/env bash
# Demo project hook: PostgreSQL on a private network + a web container on edge.
set -euo pipefail
name="\$SPILLWAY_WORKSPACE_NAME"
# What spillway-env checks after up: limits, capabilities, no-new-privileges, no published port.
safe=(--cpus "\$SPILLWAY_CONTAINER_CPUS" --cap-drop=ALL --security-opt=no-new-privileges)
db_caps=(--cap-add=CHOWN --cap-add=DAC_OVERRIDE --cap-add=FOWNER --cap-add=SETGID --cap-add=SETUID)
case "\$1" in
  up)
    podman network exists "\$name-data" || podman network create --internal "\$name-data" >/dev/null
    podman container exists "\$name-db" || podman run -d --name "\$name-db" "\${safe[@]}" "\${db_caps[@]}" --network "\$name-data" \\
      -e POSTGRES_USER=demo -e POSTGRES_PASSWORD=demo -e POSTGRES_DB=demo \\
      -v "\$name-db:/var/lib/postgresql/data" --memory 256m --memory-swap 256m --pids-limit 200 $PG_IMAGE >/dev/null
    podman container exists "\$name-web" || podman run -d --name "\$name-web" "\${safe[@]}" --cap-add=NET_BIND_SERVICE \\
      --network "\$SPILLWAY_EDGE_NETWORK" --network-alias "\$name-web" \\
      --memory 64m --memory-swap 64m --pids-limit 64 $WEB_IMAGE >/dev/null
    for _ in \$(seq 1 30); do podman exec "\$name-db" pg_isready -U demo -q && exit 0; sleep 1; done
    exit 1 ;;
  down)
    podman rm -f "\$name-web" "\$name-db" >/dev/null 2>&1 || true
    podman volume rm -f "\$name-db" >/dev/null 2>&1 || true
    podman network rm -f "\$name-data" >/dev/null 2>&1 || true ;;
esac
EOF
chmod +x "$DEMO/.spillway/workspace.sh"
git -C "$DEMO" init -q -b main
git -C "$DEMO" add .
git -C "$DEMO" -c user.name="Spillway check" -c user.email=check@invalid commit -qm "demo project"

slug_a=$(bash -c "source $(command -v "$SPILLWAY_ENV"); slugify $BRANCH_A")
slug_b=$(bash -c "source $(command -v "$SPILLWAY_ENV"); slugify $BRANCH_B")

cleanup() {
  "$SPILLWAY_ENV" workspace down "$slug_a" &>/dev/null
  "$SPILLWAY_ENV" workspace down "$slug_b" &>/dev/null
  [[ "$CREATED_ROOT" == 1 ]] && rm -rf "$SPILLWAY_ROOT"
}
trap cleanup EXIT

echo "== Two workspaces in parallel ($slug_a, $slug_b)"
check "up $BRANCH_A"                        "$SPILLWAY_ENV" workspace up "$DEMO" "$BRANCH_A"
check "up $BRANCH_B"                        "$SPILLWAY_ENV" workspace up "$DEMO" "$BRANCH_B"
check "worktree of A is on its branch"      test "$(git -C "$SPILLWAY_ROOT/spillway-demo/worktrees/$slug_a" branch --show-current)" = "$BRANCH_A"
check "A answers over HTTPS (wildcard cert)" https_ok "$slug_a"
check "B answers over HTTPS (wildcard cert)" https_ok "$slug_b"
check "ls --json lists both"                bash -c "\"$SPILLWAY_ENV\" workspace ls --json | grep -q '\"slug\":\"$slug_a\"' && \"$SPILLWAY_ENV\" workspace ls --json | grep -q '\"slug\":\"$slug_b\"'"
check "re-running up on A is idempotent"    "$SPILLWAY_ENV" workspace up "$DEMO" "$BRANCH_A"

echo "== Independent databases"
check "write a row in A's database"         psql_in "$slug_a" "CREATE TABLE marker(v text); INSERT INTO marker VALUES ('only-in-a');"
check "A sees its row"                      test "$(psql_in "$slug_a" 'SELECT v FROM marker')" = only-in-a
check "B does not have A's table"           not psql_in "$slug_b" 'SELECT v FROM marker'
check "database not reachable from edge"    not podman run --rm --network edge "${LIMITS[@]}" "$PG_IMAGE" pg_isready -h "ws-$slug_a-db" -t 3

echo "== Teardown"
check "down A"                              "$SPILLWAY_ENV" workspace down "$slug_a"
check "nothing left from A"                 no_leftovers "$slug_a"
check "B still answers after A is gone"     https_ok "$slug_b"
check "down B"                              "$SPILLWAY_ENV" workspace down "$slug_b"
check "nothing left from B"                 no_leftovers "$slug_b"
check "branches kept after down"            git -C "$DEMO" show-ref -q --verify "refs/heads/$BRANCH_A"

echo
if (( fails > 0 )); then echo "$fails check(s) failed"; exit 1; fi
echo "All checks passed"
