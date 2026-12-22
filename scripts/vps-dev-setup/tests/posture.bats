#!/usr/bin/env bats
# Posture check of spillway-env.sh after `workspace up`: the rules (pure), then the lifecycle
# with a fake podman. Same criteria as crates/spillway-engine/src/posture.rs.
bats_require_minimum_version 1.5.0

setup() {
  export DEV_DOMAIN=dev.example.com HOME="$BATS_TEST_TMPDIR/home" SPILLWAY_ALLOW_ROOT=1
  export LIMITS_FILE="$BATS_TEST_TMPDIR/limits" STATE_DIR="$HOME/state" ROUTES_DIR="$HOME/routes"
  mkdir -p "$STATE_DIR"
  SE="$BATS_TEST_DIRNAME/../bin/spillway-env.sh"
  source "$SE"
  SOCKET=/run/user/1000/podman/podman.sock
}

safe_facts() {
  printf '%s\n' 'privileged false' 'network "bridge"' 'pid "private"' 'ipc "shareable"' \
    'uts "private"' 'cpus 1000000000' 'memory 67108864' 'pids 64' 'cap CAP_CHOWN' \
    'security "no-new-privileges"' 'mount "/srv/data"' 'end'
}

@test "posture: a safe container has nothing to report" {
  run posture_violations "$SOCKET" < <(safe_facts)
  [ "$status" -eq 0 ]; [ -z "$output" ]
}

@test "posture: each broken criterion is named, alone" {
  local edit expected
  while IFS='|' read -r edit expected; do
    run posture_violations "$SOCKET" abc < <(safe_facts | sed "$edit")
    echo "$edit -> $output"
    [ "$status" -eq 0 ]; [ "$output" = "$expected" ]
  done <<'EOF'
s/^privileged.*/privileged true/|privileged container (criterion 3)
s/^cap .*/cap CAP_SYS_CHROOT/|capabilities not allowed: CAP_SYS_CHROOT (criterion 3)
/^security/d|no-new-privileges is off (criterion 3)
s/^mount.*/device "\/dev\/kvm"/|access to devices of the environment (criterion 3)
s/^cpus.*/cpus 0/|no CPU limit (criterion 4)
s/^memory.*/memory 0/|no memory limit (criterion 4)
s/^pids.*/pids -1/|no PIDs limit (criterion 4)
s/^network.*/network "host"/|shares the environment's network (criterion 5)
s/^network.*/network "ns:\/run\/x"/|shares the environment's network (criterion 5)
s/^network.*/network "container:def"/|shares the network of a container outside the workspace (criterion 5)
s/^network.*/network "container:abc"/|
s/^pid .*/pid "host"/|shares environment namespaces: pid (criterion 5)
s/^mount.*/port 5432\/tcp/|published ports: 5432/tcp (criterion 5)
s/^mount.*/mount "\/run\/user\/1000\/podman\/podman.sock"/|the container engine socket is mounted (criterion 2)
s/^mount.*/mount "\/run\/user\/1000"/|the container engine socket is mounted (criterion 2)
s/^mount.*/mount "\/"/|the container engine socket is mounted (criterion 2)
s/^mount.*/mount "\/home\/x\/docker.sock"/|the container engine socket is mounted (criterion 2)
s/^mount.*/mount "\/run\/user\/10"/|
EOF
}

@test "posture: a symbolic link to the socket's directory is followed" {
  ln -s /run/user/1000/podman "$BATS_TEST_TMPDIR/link"
  run posture_violations "$SOCKET" < <(safe_facts | sed "s|^mount.*|mount \"$BATS_TEST_TMPDIR/link\"|")
  [[ "$output" == *"socket is mounted"* ]]
}

@test "posture: missing, unknown or escaped facts are a violation, never safe" {
  local edit
  for edit in '/^end/d' '/^privileged/d' 's/^end/surprise 1\nend/' 's/^mount.*/mount "\\t"/'; do
    run posture_violations "$SOCKET" < <(safe_facts | sed "$edit")
    [[ "$output" == *"cannot be inspected"*"(criterion 8)"* ]]
  done
  run posture_violations "$SOCKET" < /dev/null
  [[ "$output" == *"no CPU limit"* ]]
}

@test "owns_container: separators, longer slugs and labels" {
  local n
  for n in ws-demo ws-demo-web ws-demo_web_1 ws-demo-22; do owns_container demo "$n" "" "" demo-2; done
  for n in ws-demo2 ws-demo-2 ws-demo-2-web ws-demo-2_db edge; do
    run ! owns_container demo "$n" "" "" demo-2
  done
  owns_container demo-2 ws-demo-2-web "" "" demo
  owns_container demo anything "" demo
  run ! owns_container demo ws-demo-web "" other
  run ! owns_container demo ws-demo-web infra demo
}

@test "container_limits: settings file, else the default; zero is not a limit" {
  [ "$(container_limits /nonexistent)" = "1 512m 256" ]
  printf 'WORKSPACE_CONTAINER_CPUS=0.5\nWORKSPACE_CONTAINER_MEMORY=1g\nWORKSPACE_CONTAINER_PIDS=100\n' > "$LIMITS_FILE"
  [ "$(container_limits "$LIMITS_FILE")" = "0.5 1g 100" ]
  printf 'WORKSPACE_CONTAINER_CPUS=0.0\nWORKSPACE_CONTAINER_MEMORY=lots\nWORKSPACE_CONTAINER_PIDS=0\n' > "$LIMITS_FILE"
  [ "$(container_limits "$LIMITS_FILE")" = "1 512m 256" ]
}

@test "one capability allowlist and one set of defaults everywhere" {
  local group="$BATS_TEST_DIRNAME/../bin/spillway-group.sh" boot="$BATS_TEST_DIRNAME/../vps/bootstrap.sh"
  local spec="$BATS_TEST_DIRNAME/../../../crates/spillway-engine/src/spec.rs" k
  for k in ALLOWED_CAPABILITIES DEFAULT_CONTAINER_CPUS DEFAULT_CONTAINER_MEMORY DEFAULT_CONTAINER_PIDS; do
    grep -q "^$k=" "$SE"
    [ "$(grep "^$k=" "$SE")" = "$(grep "^$k=" "$group")" ]
  done
  for k in CPUS MEMORY PIDS; do
    [ "$(sed -n "s/^DEFAULT_CONTAINER_$k=//p" "$SE")" = "$(sed -n "s/^WORKSPACE_CONTAINER_$k=//p" "$boot")" ]
  done
  [ -f "$spec" ] || skip "engine crate not here"
  [ "$(grep -o '"CAP_[A-Z_]*"' "$spec" | tr -d '"' | sed 's/^CAP_//' | sort -u | xargs)" \
    = "$(tr ' ' '\n' <<< "$ALLOWED_CAPABILITIES" | sort | xargs)" ]
}

# --- Lifecycle with a fake podman --------------------------------------------
# $FAKE/ps: what `ps -a` lists. $FAKE/<id>: facts of a container (none: inspect fails).
# $FAKE/gone: ids that no longer exist. Every call is logged.

fake_setup() {
  export FAKE="$BATS_TEST_TMPDIR/fake" SPILLWAY_WORKSPACE_WAIT=5 SPILLWAY_ROOT="$BATS_TEST_TMPDIR/root"
  export LAYOUT_VERSION_FILE="$BATS_TEST_TMPDIR/lv" MIGRATE_LOCK_FILE="$BATS_TEST_TMPDIR/lock"
  echo 3 > "$LAYOUT_VERSION_FILE"
  mkdir -p "$FAKE" "$BATS_TEST_TMPDIR/bin"; touch "$FAKE/ps" "$FAKE/gone" "$FAKE/log"
  cat > "$BATS_TEST_TMPDIR/bin/podman" <<'EOF'
#!/bin/bash
printf '%s\n' "${*//$'\n'/ }" >> "$FAKE/log"
last=${*: -1}
case "$1 $2" in
  "ps "*) cat "$FAKE/ps" ;;
  "info "*) echo /run/user/1000/podman/podman.sock ;;
  "inspect "*) cat "$FAKE/$last" 2>/dev/null || exit 125 ;;
  "volume inspect") cat "$FAKE/volume-$last" ;;
  "container exists") ! grep -qx "$last" "$FAKE/gone" ;;
  "stop "*) [ ! -e "$FAKE/stuck" ] ;;
esac
EOF
  printf '#!/bin/sh\nprintf 200\n' > "$BATS_TEST_TMPDIR/bin/curl"
  chmod +x "$BATS_TEST_TMPDIR/bin/"*
  export PATH="$BATS_TEST_TMPDIR/bin:$PATH"
  local repo="$SPILLWAY_ROOT/demo/repo"
  mkdir -p "$repo/.spillway"
  printf '#!/bin/sh\nenv | grep ^SPILLWAY_ > "$HOME/hook.env"\n[ ! -e "$FAKE/hook-fails" ]\n' > "$repo/.spillway/workspace.sh"
  chmod +x "$repo/.spillway/workspace.sh"
  git init -q -b main "$repo"
  git -C "$repo" add .
  git -C "$repo" -c user.name=t -c user.email=t@t commit -qm init
}

container() { # id name [sed-edit of the safe facts]
  printf '%s %s "" ""\n' "$1" "$2" >> "$FAKE/ps"
  safe_facts | sed "${3:-}" > "$FAKE/$1"
}
stops() { sed -n 's/^stop -t [0-9]* //p' "$FAKE/log" | xargs; }

@test "up: compliant containers pass, nothing is stopped, the hook gets the limits" {
  fake_setup
  echo WORKSPACE_CONTAINER_CPUS=2 > "$LIMITS_FILE"
  container a1 ws-a-web; container a2 ws-a-db
  run --separate-stderr bash "$SE" workspace up demo a
  [ "$status" -eq 0 ]; [ "$output" = "https://a.dev.example.com" ]
  [ -z "$(stops)" ]
  grep -qx 'SPILLWAY_CONTAINER_CPUS=2' "$HOME/hook.env"
  grep -qx 'SPILLWAY_CONTAINER_MEMORY=512m' "$HOME/hook.env"
  grep -qx 'SPILLWAY_CONTAINER_PIDS=256' "$HOME/hook.env"
  grep -qx "SPILLWAY_CONTAINER_CAPABILITIES=$ALLOWED_CAPABILITIES" "$HOME/hook.env"
}

@test "up: a violation names container and criterion, stops this workspace only, adds no route" {
  fake_setup
  container a1 ws-a-web; container a2 ws-a-db 's/^cpus.*/cpus 0/'
  container b1 ws-a-b-web 's/^cpus.*/cpus 0/'; container t1 traefik '/^security/d'
  touch "$STATE_DIR/a-b.workspace"
  run bash "$SE" workspace up demo a
  [ "$status" -eq 1 ]
  [[ "$output" == *"posture_violation: ws-a-db: no CPU limit (criterion 4)"* ]]
  [[ "$output" != *ws-a-b-web* && "$output" != *"ws-a-web:"* && "$output" != *traefik* ]]
  [ "$(stops)" = "a1 a2" ]
  [ ! -e "$ROUTES_DIR/ws-a.yml" ]
}

@test "up: a hook that fails does not escape the check" {
  fake_setup
  touch "$FAKE/hook-fails"
  container a1 ws-a-web 's/^privileged.*/privileged true/'
  run bash "$SE" workspace up demo a
  [ "$status" -eq 1 ]; [[ "$output" == *"ws-a-web: privileged container"* ]]
  [ "$(stops)" = a1 ]
}

@test "up: a container that cannot be inspected is a violation, one that vanished is not" {
  fake_setup
  container a1 ws-a-web; container a2 ws-a-job; rm "$FAKE/a2"
  echo a2 > "$FAKE/gone"
  run bash "$SE" workspace up demo a
  [ "$status" -eq 0 ]
  : > "$FAKE/gone"
  run bash "$SE" workspace up demo a
  [ "$status" -eq 1 ]; [[ "$output" == *"ws-a-job: cannot be inspected (criterion 8)"* ]]
}

@test "up: a volume that mounts the socket's directory is a violation; a failed stop is reported" {
  fake_setup
  touch "$FAKE/stuck"
  container a1 ws-a-web 's/^mount.*/volume data/'
  : > "$FAKE/volume-data"
  run bash "$SE" workspace up demo a
  [ "$status" -eq 0 ]
  echo 'device "/run/user/1000/podman"' > "$FAKE/volume-data"
  run bash "$SE" workspace up demo a
  [ "$status" -eq 1 ]
  [[ "$output" == *"ws-a-web: the container engine socket is mounted (criterion 2)"* ]]
  [[ "$output" == *"could not stop ws-a-web"* ]]
}
