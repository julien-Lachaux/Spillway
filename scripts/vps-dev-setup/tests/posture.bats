#!/usr/bin/env bats
# Posture check of spillway-env.sh after `workspace up`: the rules (pure), then the lifecycle
# with a fake podman. Same criteria as crates/spillway-engine/src/posture.rs.
bats_require_minimum_version 1.5.0

setup() {
  export SPILLWAY_DEV_DOMAIN=dev.example.com HOME="$BATS_TEST_TMPDIR/home" SPILLWAY_ALLOW_ROOT=1
  export SPILLWAY_LIMITS_FILE="$BATS_TEST_TMPDIR/limits" SPILLWAY_STATE_DIR="$HOME/state" SPILLWAY_ROUTES_DIR="$HOME/routes"
  mkdir -p "$SPILLWAY_STATE_DIR"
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

@test "owns_object: separators, longer slugs and labels" {
  local n
  for n in ws-demo ws-demo-web ws-demo_web_1 ws-demo-22; do owns_object demo "$n" "" "" demo-2; done
  for n in ws-demo2 ws-demo-2 ws-demo-2-web ws-demo-2_db edge; do
    run ! owns_object demo "$n" "" "" demo-2
  done
  owns_object demo-2 ws-demo-2-web "" "" demo
  owns_object demo anything "" demo
  run ! owns_object demo ws-demo-web "" other
  run ! owns_object demo ws-demo-web infra demo
}

@test "audits_object: the name or this workspace's label, whatever the other labels" {
  audits_object demo ws-demo-web demo-2
  audits_object demo custom demo
  # The name of a longer workspace begins like this one's: audited too.
  audits_object demo ws-demo-2-web demo-2
  run ! audits_object demo traefik ""
  run ! audits_object demo ws-demo2-web ""
}

@test "container_limits: settings file, else the default; zero is not a limit" {
  [ "$(container_limits /nonexistent)" = "1 512m 256" ]
  printf 'SPILLWAY_WORKSPACE_CONTAINER_CPUS=0.5\nSPILLWAY_WORKSPACE_CONTAINER_MEMORY=1g\nSPILLWAY_WORKSPACE_CONTAINER_PIDS=100\n' > "$SPILLWAY_LIMITS_FILE"
  [ "$(container_limits "$SPILLWAY_LIMITS_FILE")" = "0.5 1g 100" ]
  printf 'SPILLWAY_WORKSPACE_CONTAINER_CPUS=0.0\nSPILLWAY_WORKSPACE_CONTAINER_MEMORY=lots\nSPILLWAY_WORKSPACE_CONTAINER_PIDS=0\n' > "$SPILLWAY_LIMITS_FILE"
  [ "$(container_limits "$SPILLWAY_LIMITS_FILE")" = "1 512m 256" ]
}

declare_limits() { # <dir> <toml lines...>
  mkdir -p "$1/.spillway"
  { echo 'schema_version = 1'; printf '%s\n' "${@:2}"; } > "$1/.spillway/project.toml"
}

@test "container_limits: a value too long for the arithmetic gives the default" {
  printf 'SPILLWAY_WORKSPACE_CONTAINER_CPUS=99999\nSPILLWAY_WORKSPACE_CONTAINER_MEMORY=9999999999g\nSPILLWAY_WORKSPACE_CONTAINER_PIDS=9999999999\n' > "$SPILLWAY_LIMITS_FILE"
  [ "$(container_limits "$SPILLWAY_LIMITS_FILE")" = "1 512m 256" ]
}

@test "project_limits: declared values, in any TOML form; the environment fills the rest" {
  local w="$BATS_TEST_TMPDIR/w"
  [ "$(project_limits "$w" 2>&1)" = "- - -" ]
  declare_limits "$w" '[workspace]' 'up = ["x"]'
  [ "$(project_limits "$w" 2>&1)" = "- - -" ]
  declare_limits "$w" '[workspace.limits] # more' 'cpus = 0.5' "memory = '1g'" 'pids = 1_000'
  [ "$(project_limits "$w" 2>&1)" = "0.5 1g 1000" ]
  declare_limits "$w" 'workspace = { limits = { cpus = 2 } }'
  [ "$(project_limits "$w" 2>&1)" = "2 - -" ]
  printf 'SPILLWAY_WORKSPACE_CONTAINER_CPUS=4\nSPILLWAY_WORKSPACE_CONTAINER_PIDS=100\n' > "$SPILLWAY_LIMITS_FILE"
  [ "$(applicable_limits "$SPILLWAY_LIMITS_FILE" "$w")" = "2 512m 100" ]
  # The bounds of the schema.
  declare_limits "$w" '[workspace.limits]' 'cpus = 0.01' 'memory = "8m"' 'pids = 1'
  [ "$(project_limits "$w" 2>&1)" = "0.01 8m 1" ]
  declare_limits "$w" '[workspace.limits]' 'cpus = 1024' 'memory = "999g"' 'pids = 4194304'
  [ "$(project_limits "$w" 2>&1)" = "1024 999g 4194304" ]
}

@test "project_limits: hostile or invalid values are ignored with a warning, never run or shown" {
  local w="$BATS_TEST_TMPDIR/w" bad field
  while IFS= read -r bad; do
    declare_limits "$w" '[workspace.limits]' "$bad"
    run --separate-stderr project_limits "$w"
    echo "$bad -> $output / $stderr"
    field=${bad%% *}
    [ "$status" -eq 0 ]; [ "$output" = "- - -" ]
    [[ "$stderr" == *"[workspace.limits]: invalid $field, ignored"* ]]
    [[ "$stderr" != *PWNED* ]]
  done <<'EOF'
cpus = 0
cpus = -1
cpus = 1025
cpus = nan
cpus = inf
cpus = true
cpus = "2"
cpus = "a[$(touch PWNED)]"
memory = 512
memory = "512"
memory = "7m"
memory = "1000g"
memory = "1g\n2 2g 2"
memory = "$(touch PWNED)m"
pids = 0
pids = -1
pids = 4194305
pids = 1.5
pids = true
pids = "a[$(touch PWNED)]"
EOF
  [ -z "$(find . "$BATS_TEST_TMPDIR" -maxdepth 2 -name '*PWNED*')" ]
  declare_limits "$w" '[workspace.limits]' 'PWNED = 1' 'pids = 9'
  run --separate-stderr project_limits "$w"
  [ "$output" = "- - 9" ]; [[ "$stderr" == *"unknown field, ignored"* && "$stderr" != *PWNED* ]]
}

@test "project_limits: a file that cannot be read as a definition gives the environment's values" {
  local w="$BATS_TEST_TMPDIR/w" f="$BATS_TEST_TMPDIR/w/.spillway/project.toml" make
  for make in 'echo "PWNED = [" > "$f"' 'echo "workspace = 1" > "$f"' \
    'printf "[workspace]\nlimits = 3\n" > "$f"' 'printf "a = \"\377\"\n" > "$f"' \
    '{ head -c 65536 /dev/zero | tr "\0" "#"; printf "\n[workspace.limits]\npids = 9\n"; } > "$f"' \
    'mkfifo "$f"' 'mkdir "$f"' \
    '{ printf "a = "; head -c 60000 /dev/zero | tr "\0" "["; } > "$f"'; do
    rm -rf "$w"; mkdir -p "$w/.spillway"; eval "$make"
    run --separate-stderr project_limits "$w"
    echo "$make -> $output / $stderr"
    [ "$status" -eq 0 ]; [ "$output" = "- - -" ]
    [[ "$stderr" == *"WARNING: cannot read the limits"* && "$stderr" != *PWNED* ]]
  done
}

@test "project_limits: the bounds are those of the schema" {
  local schema="$BATS_TEST_DIRNAME/../../../specs/project-definition.schema.json"
  [ -f "$schema" ] || skip "schema not here"
  run python3 - "$schema" "$SE" <<'EOF'
import json, sys
limits = json.load(open(sys.argv[1]))["properties"]["workspace"]["properties"]["limits"]["properties"]
script = open(sys.argv[2]).read()
c, m, p = limits["cpus"], limits["memory"], limits["pids"]
assert f'{c["minimum"]} <= v <= {c["maximum"]}' in script
assert f'{p["minimum"]} <= v <= {p["maximum"]}' in script
assert m["pattern"][2:-2] in script
EOF
  echo "$output"; [ "$status" -eq 0 ]
}

@test "limit_excesses: only a limit above the applicable one, named with value and limit" {
  # safe_facts: 1 CPU, 64 MiB, 64 PIDs
  run limit_excesses 1 64m 64 < <(safe_facts)
  [ "$status" -eq 0 ]; [ -z "$output" ]
  run limit_excesses 0.75 65535k 63 < <(safe_facts)
  [ "${lines[0]}" = "CPU limit 1 is above the applicable limit 0.75 (criterion 4)" ]
  [ "${lines[1]}" = "memory limit 64m is above the applicable limit 67107840 bytes (criterion 4)" ]
  [ "${lines[2]}" = "PIDs limit 64 is above the applicable limit 63 (criterion 4)" ]
  run limit_excesses 08.09 1g 100 < <(safe_facts | sed 's/^cpus.*/cpus 8090000001/')
  [ "$output" = "CPU limit 8.090000001 is above the applicable limit 8.09 (criterion 4)" ]
  # A missing limit is a violation, reported by posture_violations.
  run limit_excesses 1 1g 100 < <(safe_facts | sed 's/^cpus.*/cpus 0/; s/^pids.*/pids -1/; s/^memory.*/memory a[$(id)]/')
  [ "$status" -eq 0 ]; [ -z "$output" ]
}

@test "one capability allowlist and one set of defaults everywhere" {
  local group="$BATS_TEST_DIRNAME/../bin/spillway-group.sh" boot="$BATS_TEST_DIRNAME/../vps/bootstrap.sh"
  local spec="$BATS_TEST_DIRNAME/../../../crates/spillway-engine/src/spec.rs" k
  for k in ALLOWED_CAPABILITIES DEFAULT_CONTAINER_CPUS DEFAULT_CONTAINER_MEMORY DEFAULT_CONTAINER_PIDS; do
    grep -q "^$k=" "$SE"
    [ "$(grep "^$k=" "$SE")" = "$(grep "^$k=" "$group")" ]
  done
  for k in container_limits project_limits applicable_limits; do
    [ "$(sed -n "/^$k() {/,/^}/p" "$SE" | grep -c .)" -gt 5 ]
    [ "$(sed -n "/^$k() {/,/^}/p" "$SE")" = "$(sed -n "/^$k() {/,/^}/p" "$group")" ]
  done
  for k in CPUS MEMORY PIDS; do
    [ "$(sed -n "s/^DEFAULT_CONTAINER_$k=//p" "$SE")" = "$(sed -n "s/^SPILLWAY_WORKSPACE_CONTAINER_$k=//p" "$boot")" ]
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
  export SPILLWAY_LAYOUT_VERSION_FILE="$BATS_TEST_TMPDIR/lv" SPILLWAY_MIGRATE_LOCK_FILE="$BATS_TEST_TMPDIR/lock"
  echo 5 > "$SPILLWAY_LAYOUT_VERSION_FILE"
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
  printf '%s\t%s\t""\t""\n' "$1" "$2" >> "$FAKE/ps"
  safe_facts | sed "${3:-}" > "$FAKE/$1"
}
stops() { sed -n 's/^stop -t [0-9]* //p' "$FAKE/log" | xargs; }

@test "up: compliant containers pass, nothing is stopped, the hook gets the limits" {
  fake_setup
  echo SPILLWAY_WORKSPACE_CONTAINER_CPUS=2 > "$SPILLWAY_LIMITS_FILE"
  container a1 ws-a-web; container a2 ws-a-db
  run --separate-stderr bash "$SE" workspace up demo a
  [ "$status" -eq 0 ]; [ "$output" = "https://a.dev.example.com" ]
  [ -z "$(stops)" ]
  grep -qx 'SPILLWAY_CONTAINER_CPUS=2' "$HOME/hook.env"
  grep -qx 'SPILLWAY_CONTAINER_MEMORY=512m' "$HOME/hook.env"
  grep -qx 'SPILLWAY_CONTAINER_PIDS=256' "$HOME/hook.env"
  grep -qx "SPILLWAY_CONTAINER_CAPABILITIES=$ALLOWED_CAPABILITIES" "$HOME/hook.env"
}

@test "up: a limit above the environment's is a warning, the workspace runs" {
  fake_setup
  container a1 ws-a-web; container a2 ws-a-db 's/^cpus.*/cpus 2000000000/; s/^memory.*/memory 1073741824/'
  run --separate-stderr bash "$SE" workspace up demo a
  [ "$status" -eq 0 ]; [ "$output" = "https://a.dev.example.com" ]
  [[ "$stderr" == *"WARNING: limit_exceeded: ws-a-db: CPU limit 2 is above the applicable limit 1 (criterion 4)"* ]]
  [[ "$stderr" == *"WARNING: limit_exceeded: ws-a-db: memory limit 1024m is above the applicable limit 512m (criterion 4)"* ]]
  [[ "$stderr" != *posture_violation* && "$stderr" != *"ws-a-web:"* ]]
  [ -z "$(stops)" ]; [ -e "$SPILLWAY_ROUTES_DIR/ws-a.yml" ]
}

@test "up and down: the project's limits reach the hook and replace the environment's in the check" {
  fake_setup
  local repo="$SPILLWAY_ROOT/demo/repo"
  declare_limits "$repo" '[workspace.limits]' 'cpus = 2' 'pids = 32'
  # A hook that raises its own limits changes nothing for its containers.
  printf 'printf "[workspace.limits]\\npids = 9999\\n" > .spillway/project.toml\n' >> "$repo/.spillway/workspace.sh"
  git -C "$repo" add . && git -C "$repo" -c user.name=t -c user.email=t@t commit -qm limits
  container a1 ws-a-web 's/^cpus.*/cpus 2000000000/'
  run --separate-stderr bash "$SE" workspace up demo a
  echo "$stderr"
  [ "$status" -eq 0 ]
  grep -qx 'SPILLWAY_CONTAINER_CPUS=2' "$HOME/hook.env"
  grep -qx 'SPILLWAY_CONTAINER_MEMORY=512m' "$HOME/hook.env"
  grep -qx 'SPILLWAY_CONTAINER_PIDS=32' "$HOME/hook.env"
  [[ "$stderr" == *"ws-a-web: PIDs limit 64 is above the applicable limit 32 (criterion 4)"* ]]
  [[ "$stderr" != *"CPU limit"* ]]
  : > "$FAKE/ps"
  declare_limits "$SPILLWAY_ROOT/demo/worktrees/a" '[workspace.limits]' 'cpus = 3'
  bash "$SE" workspace down a || true   # a dirty worktree may be kept: only the hook matters here
  grep -qx 'SPILLWAY_CONTAINER_CPUS=3' "$HOME/hook.env"
}

@test "up: a missing limit still fails when the project declares one" {
  fake_setup
  local repo="$SPILLWAY_ROOT/demo/repo"
  declare_limits "$repo" '[workspace.limits]' 'cpus = 2'
  git -C "$repo" add . && git -C "$repo" -c user.name=t -c user.email=t@t commit -qm limits
  container a1 ws-a-web 's/^cpus.*/cpus 0/; s/^pids.*/pids 999/'
  run bash "$SE" workspace up demo a
  [ "$status" -eq 1 ]
  [[ "$output" == *"posture_violation: ws-a-web: no CPU limit (criterion 4)"* ]]
  [[ "$output" == *"WARNING: limit_exceeded: ws-a-web: PIDs limit 999"* ]]
  [ "$(stops)" = a1 ]
}

@test "up: a violation names container and criterion, stops this workspace only, adds no route" {
  fake_setup
  container a1 ws-a-web; container a2 ws-a-db 's/^cpus.*/cpus 0/'
  container b1 ws-a-b-web 's/^cpus.*/cpus 0/'; container b2 ws-a-b-db; container t1 traefik '/^security/d'
  touch "$SPILLWAY_STATE_DIR/a-b.workspace"
  run bash "$SE" workspace up demo a
  [ "$status" -eq 1 ]
  [[ "$output" == *"posture_violation: ws-a-db: no CPU limit (criterion 4)"* ]]
  # One of workspace a-b is audited too, and stopped only for what it breaks itself.
  [[ "$output" == *"posture_violation: ws-a-b-web: no CPU limit (criterion 4)"* ]]
  [[ "$output" != *ws-a-b-db* && "$output" != *"ws-a-web:"* && "$output" != *traefik* ]]
  [ "$(stops)" = "a1 a2 b1" ]
  [ ! -e "$SPILLWAY_ROUTES_DIR/ws-a.yml" ]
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
