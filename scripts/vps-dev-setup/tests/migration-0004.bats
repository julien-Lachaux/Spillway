#!/usr/bin/env bats
# Tests for migrations/0004-spillway-prefix.sh on a throwaway /etc/spillway and HOME: one fixture
# per settings file. runuser is stubbed: nothing here touches root or the real home.

bats_require_minimum_version 1.5.0

setup() {
  T="$BATS_TEST_TMPDIR"
  export SPILLWAY_AGENT_USER=agent SPILLWAY_AGENT_HOME="$T/home" SPILLWAY_ETC="$T/etc"
  M="$BATS_TEST_DIRNAME/../migrations/0004-spillway-prefix.sh"
  H="$SPILLWAY_AGENT_HOME"
  ETC_CONF="$SPILLWAY_ETC/environment.conf"; LOCAL_CONF="$H/.config/spillway/environment.conf"
  CLIENT_CONF="$H/.config/runq/config"; PROJECT_CONF="$H/runq/projects/toy/project.conf"
  mkdir -p "$T/stub" "$SPILLWAY_ETC" "$H/.config/spillway" "$H/.config/runq" "$H/.local/bin" \
    "$H/runq/bin" "$H/runq/projects/toy" "$H/runq/projects/clean"
  printf '#!/bin/sh\necho "$*" >> "%s/runuser.log"\nshift 3\nexec "$@"\n' "$T" > "$T/stub/runuser"
  chmod +x "$T/stub/runuser"
  export PATH="$T/stub:$PATH" SPILLWAY_AGENT_PATH="$T/stub:$PATH"
  # No final newline, on purpose: kept as it is.
  printf '%s\n' '# highest MAX_WORKSPACES allowed' ENV_NAME=dev-server-1 DEV_DOMAIN=dev.example.com \
    'SPILLWAY_OPERATOR=Jane "J" Doe' MAX_WORKSPACES=4 MAX_WORKSPACES_CEILING=6 WORKSPACE_CONTAINER_CPUS=1 \
    '' WORKSPACE_CONTAINER_MEMORY=512m WORKSPACE_CONTAINER_PIDS=256 AUTO_UPDATE=patch MAX_RUNS=1 \
    MAX_RUNS_CEILING=4 EDGE_NETWORK=edge MAX_RUNS_EXTRA=x > "$ETC_CONF"
  printf 'UNKNOWN=MAX_RUNS=2' >> "$ETC_CONF"
  chmod 644 "$ETC_CONF"
  printf 'ENV_NAME=laptop\n' > "$LOCAL_CONF"
  printf '%s\n' '# client' 'export RUNQ_HOST=runq-runner  # the alias' '  RUNQ_PROJECT="toy"' \
    "RUNQ_BASE=''" 'OTHER="a b; $HOME"' > "$CLIENT_CONF"
  chmod 600 "$CLIENT_CONF"
  printf '%s\n' TEST_MAX_WORKERS=2 'NODE_OPTIONS="--max-old-space-size=4096"' RUNQ_BASE_REF=upstream/main \
    RUNQ_HOST=mine > "$PROJECT_CONF"
  printf 'TURBO_X=$(nproc)\nif true; then A=1; fi\n' > "$H/runq/projects/clean/project.conf"
  cp "$BATS_TEST_DIRNAME/../runq/client/runq-remote" "$H/.local/bin/"
  cp "$BATS_TEST_DIRNAME/../runq/server/runq" "$H/runq/bin/"
}

snapshot() { (cd "$T" && find home etc -printf '%p %m %i\n' | sort; find home etc -type f -exec sha256sum {} + | sort); }

@test "0004 plan: lists every key with both names, changes nothing" {
  printf 'export DEV_DOMAIN=x\n' > "$H/.bashrc"
  local before; before=$(snapshot)
  run bash "$M" plan
  [ "$status" -eq 0 ]
  [[ "$output" == *"rename-key MAX_WORKSPACES SPILLWAY_MAX_WORKSPACES $ETC_CONF"* ]]
  [[ "$output" == *"rename-key ENV_NAME SPILLWAY_ENV_NAME $LOCAL_CONF"* ]]
  [[ "$output" == *"rename-key RUNQ_HOST SPILLWAY_RUNQ_HOST $CLIENT_CONF"* ]]
  [[ "$output" == *"rename-key RUNQ_BASE_REF SPILLWAY_RUNQ_BASE_REF $PROJECT_CONF"* ]]
  [[ "$output" == *"note: $H/.bashrc sets former names"* ]]
  [ "$(snapshot)" = "$before" ]
}

@test "0004 apply: environment.conf, only the known keys change; mode kept, backup next to it" {
  cp "$ETC_CONF" "$T/before"
  run bash "$M" apply
  [ "$status" -eq 0 ]
  printf '%s\n' '# highest MAX_WORKSPACES allowed' SPILLWAY_ENV_NAME=dev-server-1 SPILLWAY_DEV_DOMAIN=dev.example.com \
    'SPILLWAY_OPERATOR=Jane "J" Doe' SPILLWAY_MAX_WORKSPACES=4 SPILLWAY_MAX_WORKSPACES_CEILING=6 \
    SPILLWAY_WORKSPACE_CONTAINER_CPUS=1 '' SPILLWAY_WORKSPACE_CONTAINER_MEMORY=512m \
    SPILLWAY_WORKSPACE_CONTAINER_PIDS=256 SPILLWAY_AUTO_UPDATE=patch SPILLWAY_MAX_RUNS=1 \
    SPILLWAY_MAX_RUNS_CEILING=4 SPILLWAY_EDGE_NETWORK=edge MAX_RUNS_EXTRA=x > "$T/expected"
  printf 'UNKNOWN=MAX_RUNS=2' >> "$T/expected"
  cmp "$ETC_CONF" "$T/expected"
  [ "$(stat -c %a "$ETC_CONF")" = 644 ]
  cmp "$ETC_CONF".bak-spillway-* "$T/before"
  [ "$(ls "$SPILLWAY_ETC" | wc -l)" -eq 2 ]   # no temporary file left
  [ "$(cat "$LOCAL_CONF")" = SPILLWAY_ENV_NAME=laptop ]
}

@test "0004 apply: runq files, Spillway's keys only; same settings once read by bash" {
  run bash "$M" apply
  [ "$status" -eq 0 ]
  [ "$(cat "$CLIENT_CONF")" = "# client
export SPILLWAY_RUNQ_HOST=runq-runner  # the alias
  SPILLWAY_RUNQ_PROJECT=\"toy\"
SPILLWAY_RUNQ_BASE=''
OTHER=\"a b; \$HOME\"" ]
  [ "$(stat -c %a "$CLIENT_CONF")" = 600 ]
  # RUNQ_HOST means nothing in a project.conf: it belongs to the project.
  [ "$(cat "$PROJECT_CONF")" = 'TEST_MAX_WORKERS=2
NODE_OPTIONS="--max-old-space-size=4096"
SPILLWAY_RUNQ_BASE_REF=upstream/main
RUNQ_HOST=mine' ]
  [ "$(ls "$CLIENT_CONF".bak-spillway-* "$PROJECT_CONF".bak-spillway-* | wc -l)" -eq 2 ]
  [ "$(ls "$H/runq/projects/clean")" = project.conf ]   # nothing to rename: untouched, shell code or not
  [ "$(cut -d' ' -f1-3 "$T/runuser.log" | sort -u)" = "-u agent --" ]
}

@test "0004: a second run is a no-op" {
  bash "$M" apply >/dev/null
  local before; before=$(snapshot)
  run bash "$M" apply
  [ "$status" -eq 0 ]; [ -z "$output" ]
  [ "$(snapshot)" = "$before" ]
  run bash "$M" plan;  [ -z "$output" ]
  run bash "$M" check; [ "$status" -eq 0 ]
}

@test "0004: both names in a file, the new one is kept as it is and the former line removed" {
  printf 'SPILLWAY_MAX_WORKSPACES=9\nMAX_WORKSPACES=2\nMAX_WORKSPACES=3\n' > "$ETC_CONF"
  run bash "$M" apply
  [ "$status" -eq 0 ]; [[ "$output" == *"remove-key MAX_WORKSPACES $ETC_CONF"* ]]
  [ "$(cat "$ETC_CONF")" = SPILLWAY_MAX_WORKSPACES=9 ]
}

@test "0004: missing files are fine" {
  rm -r "$ETC_CONF" "$H/.config" "$H/runq"
  run bash "$M" check; [ "$status" -eq 0 ]
  run bash "$M" apply; [ "$status" -eq 0 ]; [ -z "$output" ]
}

# refused <file> <line>: with this line added, check and apply refuse, name the file and the line
# number but not the content, and change nothing in any file
refused() {
  local saved before n; saved=$(cat "$1"); printf '\n%s\n' "$2" >> "$1"
  n=$(grep -c '' "$1"); before=$(snapshot)
  local sub
  for sub in check apply; do
    run bash "$M" "$sub"
    [ "$status" -ne 0 ] || { echo "accepted: $2" >&2; return 1; }
    [[ "$output" == *"$1:$n: "* && "$output" != *s3cret* ]]
  done
  [ "$(snapshot)" = "$before" ]
  printf '%s\n' "$saved" > "$1"
}

@test "0004: a malformed line in environment.conf is refused, nothing changes anywhere" {
  local l
  for l in 'DEV_DOMAIN = s3cret' ' MAX_RUNS=2' 'export MAX_RUNS=2' 's3cret' 'MAX RUNS=2'; do refused "$ETC_CONF" "$l"; done
}

@test "0004: a malformed line in a runq file is refused, nothing changes anywhere" {
  local l
  for l in 'RUNQ_SSH = s3cret' 'A=1 RUNQ_SSH=x' 'A=1; RUNQ_SSH=x' 'A="s3cret' 'A=$(s3cret)' 'A=(1 2)' 'A+=1' \
    'A=x\' 'if true; then' 'A=`id`' 'A="${RUNQ_HOST}:22"'; do refused "$CLIENT_CONF" "$l"; done
  refused "$PROJECT_CONF" 'export A B'
}

@test "0004: an installed runq-remote or runq that ignores the new names is refused" {
  echo '#old' > "$H/.local/bin/runq-remote"
  run bash "$M" check
  [ "$status" -ne 0 ]; [[ "$output" == *"runq-remote is too old"*"install -m 755"* ]]
  rm "$H/.local/bin/runq-remote"; echo '#old' > "$H/runq/bin/runq"
  run bash "$M" check
  [ "$status" -ne 0 ]; [[ "$output" == *"runq/bin/runq is too old"* ]]
}

@test "0004: the agent part runs alone, for an account without spillway-migrate" {
  [ "$EUID" -ne 0 ] || skip "the agent part refuses root"
  local before; before=$(sha256sum "$ETC_CONF")
  HOME="$H" run bash "$M" agent-apply
  [ "$status" -eq 0 ]
  grep -q '^export SPILLWAY_RUNQ_HOST=' "$CLIENT_CONF"
  [ "$(sha256sum "$ETC_CONF")" = "$before" ]; [ ! -e "$T/runuser.log" ]
}

@test "0004: a linked settings file stays a link" {
  mv "$CLIENT_CONF" "$H/dotfile"; ln -s "$H/dotfile" "$CLIENT_CONF"
  run bash "$M" apply
  [ "$status" -eq 0 ]; [ -L "$CLIENT_CONF" ]; grep -q SPILLWAY_RUNQ_HOST "$H/dotfile"
}
