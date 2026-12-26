#!/usr/bin/env bats
# Which containers, volumes and networks belong to a workspace: `workspace down`, `ls`, `stats`
# and the posture check with a fake podman and three slugs that extend one another. Same cases
# as crates/spillway-engine/tests/workspace_rules.rs.
bats_require_minimum_version 1.5.0

# $FAKE/{containers,volumes,networks}: "<id> <name> <state>|<kind label>|<workspace label>".
# rm and stop are logged and change nothing real.
setup() {
  export HOME="$BATS_TEST_TMPDIR/home" SPILLWAY_DEV_DOMAIN=dev.example.com SPILLWAY_ALLOW_ROOT=1
  export SPILLWAY_LIMITS_FILE="$BATS_TEST_TMPDIR/limits" SPILLWAY_STATE_DIR="$HOME/state" SPILLWAY_ROUTES_DIR="$HOME/routes"
  export SPILLWAY_ROOT="$BATS_TEST_TMPDIR/root" SPILLWAY_WORKSPACE_WAIT=5 FAKE="$BATS_TEST_TMPDIR/fake"
  export SPILLWAY_LAYOUT_VERSION_FILE="$BATS_TEST_TMPDIR/lv" SPILLWAY_MIGRATE_LOCK_FILE="$BATS_TEST_TMPDIR/lock"
  SE="$BATS_TEST_DIRNAME/../bin/spillway-env.sh"
  echo 6 > "$SPILLWAY_LAYOUT_VERSION_FILE"
  mkdir -p "$SPILLWAY_STATE_DIR" "$SPILLWAY_ROUTES_DIR" "$FAKE" "$BATS_TEST_TMPDIR/bin"
  touch "$FAKE/log" "$FAKE/containers" "$FAKE/volumes" "$FAKE/networks"
  cat > "$BATS_TEST_TMPDIR/bin/podman" <<'FAKEEOF'
#!/bin/bash
list() { # <file> [running]
  local head id name state kind label
  while IFS='|' read -r head kind label; do
    read -r id name state <<< "$head"
    [[ "${2:-}" != running || "$state" == up ]] || continue
    printf '%s\t%s\t"%s"\t"%s"\n' "$id" "$name" "${kind#-}" "${label#-}"
  done < "$FAKE/$1"
}
printf '%s\n' "${*//$'\n'/ }" >> "$FAKE/log"
case "$1 ${2:-}" in
  "ps -a") list containers ;;
  "ps "*) list containers running ;;
  "volume ls") list volumes ;;
  "network ls") [[ "$*" == *'index .Network.Labels '* ]] || exit 125; list networks ;;
  "inspect "*) exit 125 ;;
  "container rm"|"volume rm"|"network rm") [ ! -e "$FAKE/fail-$1" ] ;;
esac
FAKEEOF
  printf '#!/bin/sh\nprintf 200\n' > "$BATS_TEST_TMPDIR/bin/curl"
  chmod +x "$BATS_TEST_TMPDIR/bin/"*
  export PATH="$BATS_TEST_TMPDIR/bin:$PATH"
  REPO="$SPILLWAY_ROOT/app/repo"
  mkdir -p "$REPO/.spillway"
  printf '#!/bin/sh\necho "$1 $SPILLWAY_WORKSPACE_SLUG" >> "$HOME/hook.log"\n' > "$REPO/.spillway/workspace.sh"
  chmod +x "$REPO/.spillway/workspace.sh"
  git init -q -b main "$REPO"
  git -C "$REPO" add .
  git -C "$REPO" -c user.name=t -c user.email=t@t commit -qm init
  local s
  for s in demo demo-2 demo-2-x; do bash "$SE" workspace up app "$s" 2>/dev/null; done
  : > "$FAKE/log"
  cat > "$FAKE/containers" <<'LIST'
c1 ws-demo-web up|-|-
c2 ws-demo_db_1 up|-|-
c3 ws-demo exited|-|-
c4 ws-demo-2-web up|-|-
c5 ws-demo-2_db_1 up|-|-
c6 ws-demo-2-x-web up|-|-
c7 ws-demo2-web up|-|-
c8 ws-demo-moved up|-|demo-2
c9 custom-name up|-|demo
c10 ws-demo-proxy up|infra|demo
c11 traefik up|-|-
LIST
}

called() { sed -n "s/^$1 //p" "$FAKE/log" | xargs; }

@test "down: removes the containers of exactly that workspace" {
  run bash "$SE" workspace down demo
  [ "$status" -eq 0 ]
  [ "$(called 'container rm -f')" = "c1 c2 c3 c9" ]
  [ ! -e "$SPILLWAY_STATE_DIR/demo.workspace" ]; [ ! -e "$SPILLWAY_ROUTES_DIR/ws-demo.yml" ]
  [ -e "$SPILLWAY_STATE_DIR/demo-2.workspace" ]; [ -e "$SPILLWAY_ROUTES_DIR/ws-demo-2.yml" ]
}

@test "down: the middle slug takes neither the shorter nor the longer one" {
  run bash "$SE" workspace down demo-2
  [ "$status" -eq 0 ]
  [ "$(called 'container rm -f')" = "c4 c5 c8" ]
  : > "$FAKE/log"
  run bash "$SE" workspace down demo-2-x
  [ "$status" -eq 0 ]
  [ "$(called 'container rm -f')" = c6 ]
}

@test "down: same rule for volumes and networks, never forced, never the edge network" {
  printf '%s\n' 'ws-demo-db ws-demo-db -|-|-' 'ws-demo_data ws-demo_data -|-|-' \
    'ws-demo-2_data ws-demo-2_data -|-|-' 'ws-demo-kept ws-demo-kept -|-|demo-2' > "$FAKE/volumes"
  printf '%s\n' 'edge edge -|-|demo' 'ws-demo_default ws-demo_default -|-|-' \
    'ws-demo-2-x-data ws-demo-2-x-data -|-|-' > "$FAKE/networks"
  run bash "$SE" workspace down demo
  [ "$status" -eq 0 ]
  [ "$(called 'volume rm')" = "ws-demo-db ws-demo_data" ]
  [ "$(called 'network rm')" = "ws-demo_default" ]
}

@test "down: nothing to remove calls no rm" {
  : > "$FAKE/containers"
  run bash "$SE" workspace down demo
  [ "$status" -eq 0 ]
  run ! grep -q ' rm' "$FAKE/log"
}

@test "down: without the hook file, warns on stderr and still cleans up" {
  rm "$SPILLWAY_ROOT/app/worktrees/demo/.spillway/workspace.sh"
  run --separate-stderr bash "$SE" workspace down demo
  [ "$status" -eq 0 ]
  [[ "$stderr" == *"WARNING"*".spillway/workspace.sh missing"* ]]
  [ -z "$output" ]
  [ "$(called 'container rm -f')" = "c1 c2 c3 c9" ]
  [ ! -e "$SPILLWAY_ROUTES_DIR/ws-demo.yml" ]; [ ! -e "$SPILLWAY_STATE_DIR/demo.workspace" ]
  [ ! -d "$SPILLWAY_ROOT/app/worktrees/demo" ]
  run ! grep -q '^down' "$HOME/hook.log"
}

@test "down: a failed removal does not stop the others and can be run again" {
  touch "$FAKE/fail-container"
  echo 'ws-demo_data ws-demo_data -|-|-' > "$FAKE/volumes"
  run bash "$SE" workspace down demo
  [ "$status" -eq 1 ]; [[ "$output" == *"not fully removed"* ]]
  [ "$(called 'volume rm')" = "ws-demo_data" ]
  [ -e "$SPILLWAY_STATE_DIR/demo.workspace" ]; [ -d "$SPILLWAY_ROOT/app/worktrees/demo" ]
  rm "$FAKE/fail-container"
  run bash "$SE" workspace down demo
  [ "$status" -eq 0 ]; [ ! -e "$SPILLWAY_STATE_DIR/demo.workspace" ]
}

@test "ls: counts the running containers of each workspace" {
  run --separate-stderr bash "$SE" workspace ls --json
  [ "$status" -eq 0 ]
  [ "$(python3 -c 'import json,sys; print(*(f"{w["slug"]}={w["containers"]}" for w in sorted(json.load(sys.stdin), key=lambda w: w["slug"])))' <<< "$output")" \
    = "demo=3 demo-2=3 demo-2-x=1" ]
}

@test "stats: only the running containers of the workspace" {
  local want
  while read -r slug want; do
    : > "$FAKE/log"
    run bash "$SE" workspace stats "$slug"
    [ "$status" -eq 0 ]
    [ "$(sed -n 's/^stats .*}} //p' "$FAKE/log")" = "$want" ]
  done <<'EOF2'
demo c1 c2 c9
demo-2 c4 c5 c8
demo-2-x c6
EOF2
}

@test "posture: a violation stops what bears the name or the label, whatever the other labels" {
  run bash "$SE" workspace up app demo     # inspect fails: every container is a violation
  [ "$status" -eq 1 ]; [[ "$output" == *"posture_violation: ws-demo_db_1:"* ]]
  # c8 (labelled demo-2) and c10 (infra) bear the name of demo; traefik (c11) is the proxy.
  # Those of demo-2 and demo-2-x (c4 to c6) begin like it, and break criterion 8 themselves.
  [ "$(sed -n 's/^stop -t [0-9]* //p' "$FAKE/log" | xargs)" = "c1 c2 c3 c4 c5 c6 c8 c9 c10" ]
  : > "$FAKE/log"
  run bash "$SE" workspace up app demo-2
  # c6, of demo-2-x, begins like demo-2.
  [ "$(sed -n 's/^stop -t [0-9]* //p' "$FAKE/log" | xargs)" = "c4 c5 c6 c8" ]
}

@test "labels with spaces: they neither hide a container nor lend it to another workspace" {
  cat > "$FAKE/containers" <<'LIST'
s1 custom-a up|two words|demo
s2 custom-b up|-|demo extra
s3 ws-demo-c up|x demo-2|-
LIST
  run bash "$SE" workspace up app demo
  [ "$(sed -n 's/^stop -t [0-9]* //p' "$FAKE/log" | xargs)" = "s1 s3" ]
  run bash "$SE" workspace down demo
  [ "$status" -eq 0 ]
  [ "$(called 'container rm -f')" = "s1 s3" ]
}
