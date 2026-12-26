#!/usr/bin/env bats
# Tests for runq/ (run queue): runq-remote talks to runq-gate through a fake ssh
# (tests/runq-fake-ssh), so the whole path client -> gate -> queue -> run is exercised without
# network. Each test gets its own runner state (SPILLWAY_RUNQ_HOME) and its own source repo.
#
# Port of the prototype's tests/test-runq.sh: 29 original checks (P01-P29) plus the 6 checks of
# the client base (B1-B6), and later additions (S1-S5, C1-C3, D1-D11). Each @test name starts with its id; the mapping
# is in specs/spec-runq.md.

bats_require_minimum_version 1.5.0

RUNQ_DIR="$BATS_TEST_DIRNAME/../runq"

setup() {
  T="$BATS_TEST_TMPDIR"
  export SPILLWAY_RUNQ_HOME="$T/runq" RUNQ_BIN="$RUNQ_DIR/server" SPILLWAY_RUNQ_POLL=0.2 SPILLWAY_RUNQ_KILL_GRACE=2
  export SPILLWAY_RUNQ_SSH="$BATS_TEST_DIRNAME/runq-fake-ssh" SPILLWAY_RUNQ_HOST=runner SPILLWAY_RUNQ_PROJECT=toy
  export SPILLWAY_RUNQ_CONFIG=/nonexistent HOME="$T/home"
  unset SPILLWAY_RUNQ_BASE SPILLWAY_RUNQ_JOB_TIMEOUT
  export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
  export GIT_AUTHOR_NAME=t GIT_AUTHOR_EMAIL=t@t GIT_COMMITTER_NAME=t GIT_COMMITTER_EMAIL=t@t
  mkdir -p "$HOME"
  RUNQ="$RUNQ_BIN/runq"
  GATE="$RUNQ_BIN/runq-gate"
  REMOTE="$RUNQ_DIR/client/runq-remote"
  "$RUNQ" init toy 2>/dev/null
  SRC="$T/src"
  git init -q -b main "$SRC"
  cd "$SRC" || return 1
  printf 'node_modules\n.env\n' >.gitignore
  echo one >tracked.txt
  mkdir sub && echo x >sub/f.txt
  git add -A && git commit -q -m init
  TRACE="$T/trace"
}

# Nothing survives a test, even a failed one whose tasks are still held.
teardown() {
  local pids
  pids="$(runq_procs)" # listed first: in a pipe, the killer would be on the list
  # shellcheck disable=SC2086 # one word per pid
  [ -z "$pids" ] || kill -9 $pids 2>/dev/null || true
}

# The scripts never get bats' fd 3: a process left in the background would hang the suite.
remote() { "$REMOTE" "$@" 3>&-; }
runq() { "$RUNQ" "$@" 3>&-; }
gate() { SSH_ORIGINAL_COMMAND="$1" "$GATE" 3>&-; }
trace() { tr '\n' ' ' <"$TRACE"; }
b64() { printf '%s' "$1" | base64 -w0; }
# For `runq run` called directly (no --job): the commit must already be in the bare repo.
pushed_head() {
  git push -q "$SPILLWAY_RUNQ_HOME/repos/toy.git" HEAD:refs/runq/seed 2>/dev/null
  git rev-parse HEAD
}

# Waiting on explicit conditions, never on a fixed delay: polls until the command succeeds, fails the
# test after 30 s. The deadline only bounds a broken run; it is never part of what a case proves.
wait_until() {
  local end=$((SECONDS + 30))
  until "$@"; do
    [ "$SECONDS" -lt "$end" ] || {
      echo "timed out waiting for: $*" >&2
      return 1
    }
    sleep 0.05
  done
}
# queued <label>: the task has its ticket, so its place in the arrival order is settled.
queued() { grep -qsx "label=$1" "$SPILLWAY_RUNQ_HOME"/queue/tickets/*; }
# started <label> <line>: the command wrote <line> to the trace, and its ticket has the process group.
# runq writes the group after it installed its signal handlers: from here on, a cancellation, a
# disconnection or a kill -9 is one of a running task.
started() {
  local f
  f="$(grep -lsx "label=$1" "$SPILLWAY_RUNQ_HOME"/queue/tickets/*)" || return 1
  grep -qs '^jobpg=' "$f" && grep -qsx "$2" "$TRACE"
}
# Pids of every process started with this test's SPILLWAY_RUNQ_HOME (unique per test, so other copies of the
# suite are not seen). The probe itself runs without the variable.
runq_procs() {
  local key="SPILLWAY_RUNQ_HOME=$SPILLWAY_RUNQ_HOME"
  (
    unset SPILLWAY_RUNQ_HOME
    grep -lszxF -- "$key" /proc/[0-9]*/environ | cut -d/ -f3
  ) || true
}
no_runq_procs() { [ -z "$(runq_procs)" ]; }

# --- 1. exit code and output ----------------------------------------------------------------------

@test "P01 exit code of the remote command" {
  run --separate-stderr remote -- sh -c 'echo hello; exit 7'
  [ "$status" -eq 7 ]
}

@test "P02 output of the remote command" {
  run --separate-stderr remote -- sh -c 'echo hello; exit 7'
  [ "$output" = hello ]
}

@test "E1 a command ending with 2 or 64 keeps its status, and the runner says it ran" {
  local code
  for code in 2 64 69; do
    run --separate-stderr remote -- sh -c "exit $code"
    [ "$status" -eq "$code" ]
    # shellcheck disable=SC2154 # $stderr is set by run --separate-stderr
    [[ "$stderr" == *"runq: end of "*": code $code, done, "* ]]
  done
}

@test "E2 a refusal of runq-remote or of the runner: code 64, and no end of task" {
  run --separate-stderr remote --project "Not Valid" -- true
  [ "$status" -eq 64 ]
  run --separate-stderr gate 'runq nothing'
  [ "$status" -eq 64 ]
  [[ "$stderr" != *"runq: end of "* ]]
}

# --- 2. snapshot ----------------------------------------------------------------------------------

@test "P03 snapshot: uncommitted change and new file sent, ignored files not sent" {
  echo two >tracked.txt
  echo new >new.txt
  echo secret >.env
  run --separate-stderr remote -- sh -c 'cat tracked.txt new.txt; test -e .env && echo ENV_PRESENT'
  [ "$(tr '\n' ' ' <<<"$output")" = "two new " ]
}

@test "P04 snapshot: local index left intact" {
  echo two >tracked.txt
  echo new >new.txt
  remote -- true 2>/dev/null
  [ "$(git status --porcelain | tr '\n' ' ')" = " M tracked.txt ?? new.txt " ]
}

@test "S1 snapshot: same-size edit made in the second of the last index write is sent" {
  # Git only re-reads such a file when the index is not newer than the entry: the temporary index
  # must keep the mtime of the original. Times are forced, so the case does not depend on the clock.
  git config core.trustctime false
  touch -d @1000000000 tracked.txt
  git add tracked.txt
  echo two >tracked.txt
  touch -d @1000000000 tracked.txt .git/index
  run --separate-stderr remote -- cat tracked.txt
  [ "$output" = two ]
}

# --- 3-5. arguments, sub-folder, project settings -------------------------------------------------

@test "P05 arguments with spaces, quotes and special characters sent as is" {
  # shellcheck disable=SC2016
  run --separate-stderr remote -- printf '%s|' 'a b' "c'd" '$(id)' '' 'é;rm'
  [ "$output" = "a b|c'd|\$(id)||é;rm|" ]
}

@test "P06 current sub-folder kept" {
  cd sub
  # shellcheck disable=SC2016
  run --separate-stderr remote -- sh -c 'basename "$PWD"'
  [ "$output" = sub ]
}

@test "P07 project dotenv, project.conf and prepare" {
  local p="$SPILLWAY_RUNQ_HOME/projects/toy"
  echo 'KEY=value' >"$p/dotenv"
  echo 'PROJECT_VAR=42' >"$p/project.conf"
  printf '#!/bin/sh\necho prepare-ok >prepare.trace\n' >"$p/prepare"
  chmod +x "$p/prepare"
  # shellcheck disable=SC2016
  run --separate-stderr remote -- sh -c 'cat .env prepare.trace; echo "$PROJECT_VAR $SPILLWAY_RUNQ_PROJECT"'
  [ "$(tr '\n' ' ' <<<"$output")" = "KEY=value prepare-ok 42 toy " ]
}

# --- 6. one task at a time, arrival order ---------------------------------------------------------

# Four tasks, each submitted once the previous one has its ticket. Task 1 is held until the three
# others have seen that they must wait; the queue is read with task 1 running and task 2 waiting.
# The hold only frees the runner if the test dies: it must outlast the seven 30 s waits below (210 s),
# or a loaded machine releases task 1 early and the case fails for nothing. 6000 sleeps: 300 s or more.
# The `sleep 1` in a task leaves time for a task wrongly started next to it to show in the trace.
four_tasks() {
  local i hold
  hold="n=0; until [ -e $T/go ] || [ \$((n += 1)) -gt 6000 ]; do sleep 0.05; done"
  for i in 1 2 3 4; do
    remote --label "t$i" -- sh -c "echo start $i >>$TRACE; $hold; sleep 1; echo end $i >>$TRACE" \
      >/dev/null 2>"$T/err.$i" &
    wait_until queued "t$i"
    if [ "$i" = 1 ]; then
      wait_until started t1 "start 1"
    else
      wait_until grep -q 'waiting, ' "$T/err.$i"
    fi
    [ "$i" != 2 ] || runq status >"$T/status"
  done
  touch "$T/go"
  wait
}

@test "P08 mutual exclusion and arrival order" {
  four_tasks
  [ "$(trace)" = "start 1 end 1 start 2 end 2 start 3 end 3 start 4 end 4 " ] || {
    cat "$T"/err.[1-4]
    false
  }
}

@test "P09 status: one task running, one waiting" {
  four_tasks
  [ "$(grep -c 'running for' "$T/status") $(grep -c 'waiting for' "$T/status")" = "1 1" ]
}

@test "P10 waiting message shown to the client" {
  four_tasks
  grep -q 'waiting, ' "$T/err.3"
}

@test "P11 queue empty at the end" {
  four_tasks
  [ "$(runq status)" = "queue empty" ]
}

flock_waiting() {
  local p
  for p in $(runq_procs); do
    [ "$(cat "/proc/$p/comm" 2>/dev/null)" != flock ] || return 0
  done
  return 1
}

@test "S2 a finished task removes its ticket under the queue lock" {
  # Otherwise the ticket can vanish while a waiting task reads the queue, which made that task exit
  # without running its command.
  remote --label L -- sh -c "echo start >>$TRACE; until [ -e $T/go ]; do sleep 0.05; done" \
    >/dev/null 2>&1 &
  wait_until started L start
  exec 9>>"$SPILLWAY_RUNQ_HOME/queue/.lock"
  flock 9
  touch "$T/go"
  wait_until flock_waiting
  queued L
  exec 9>&-
  wait $!
  run ! queued L
}

@test "S3 a task that dies on an internal error still removes its ticket and its refs" {
  # A ticket that cannot be read (a directory) makes the queue reading fail, and set -e ends runq.
  local sha
  sha="$(git rev-parse HEAD)"
  git push -q "$SPILLWAY_RUNQ_HOME/repos/toy.git" "$sha:refs/runq/err-1" "$sha:refs/runq/err-1.base" 2>/dev/null
  mkdir -p "$SPILLWAY_RUNQ_HOME/queue/tickets/000000000000"
  run --separate-stderr runq run --project toy --job err-1 --sha "$sha" -- sh -c "echo ran >>$TRACE"
  [ "$status" -ne 0 ]
  # shellcheck disable=SC2154 # $stderr is set by run --separate-stderr
  [[ "$stderr" != *"unbound variable"* ]]
  [ ! -e "$TRACE" ]
  [ "$(cat "$SPILLWAY_RUNQ_HOME/queue/seq")" = 1 ] # it did enter the queue
  [ "$(ls "$SPILLWAY_RUNQ_HOME/queue/tickets")" = 000000000000 ]
  [ -z "$(git -C "$SPILLWAY_RUNQ_HOME/repos/toy.git" for-each-ref refs/runq)" ]
}

@test "S4 reading the queue starts no program per ticket" {
  # Waiting tasks read it at every poll with the lock held: on a loaded runner, the sed, head and cat
  # of each ticket kept the lock busy so long that a new task could not enter the queue (P10).
  remote --label L -- sh -c "until [ -e $T/go ]; do sleep 0.05; done" >/dev/null 2>&1 &
  wait_until queued L
  mkdir "$T/bin"
  local program
  for program in sed head cat grep date; do
    printf '#!/bin/sh\necho "%s $*" >>"%s"\nexec %s "$@"\n' \
      "$program" "$T/spawned" "$(command -v "$program")" >"$T/bin/$program"
  done
  chmod +x "$T"/bin/*
  PATH="$T/bin:$PATH" run runq status
  [[ "$output" == *"(L)"* ]]
  run grep -e "$SPILLWAY_RUNQ_HOME/queue" -e /proc/ "$T/spawned"
  [ "$status" -ne 0 ] # no line, or no file: none of them ran at all
  touch "$T/go"
  wait
}

# --- 7. cancellation ------------------------------------------------------------------------------

# Task A (60 s) is cancelled while B waits behind it. Exit codes go to $T/rc.a and $T/rc.b.
cancel_scenario() {
  local pa pb job rc
  remote --label A -- sh -c "echo start A >>$TRACE; sleep 60; echo end A >>$TRACE" >/dev/null 2>&1 &
  pa=$!
  wait_until started A "start A"
  remote --label B -- sh -c "echo B >>$TRACE" >/dev/null 2>&1 &
  pb=$!
  wait_until queued B
  job="$(runq status | sed -n '1s/^1\. \([^ ]*\).*/\1/p')"
  remote cancel "$job" 2>/dev/null
  rc=0; wait "$pa" || rc=$?; echo "$rc" >"$T/rc.a"
  rc=0; wait "$pb" || rc=$?; echo "$rc" >"$T/rc.b"
}

@test "P12 cancellation: code 130" {
  cancel_scenario
  [ "$(cat "$T/rc.a")" = 130 ]
}

@test "P13 the next task runs after a cancellation" {
  cancel_scenario
  [ "$(cat "$T/rc.b")" = 0 ]
}

@test "P14 cancelled command really stopped" {
  cancel_scenario
  [ "$(trace)" = "start A B " ]
}

# --- 8. client disconnected -----------------------------------------------------------------------

# runq run --stdin fed by a FIFO, which is closed while the command runs. Exit code in $T/rc.d.
disconnect_scenario() {
  local sha pd rc=0
  sha="$(git rev-parse HEAD)"
  git push -q "$SPILLWAY_RUNQ_HOME/repos/toy.git" "$sha:refs/runq/disc-1" 2>/dev/null
  mkfifo "$T/in"
  "$RUNQ" run --project toy --job disc-1 --sha "$sha" --stdin <"$T/in" >/dev/null 2>&1 3>&- &
  pd=$!
  exec 4>"$T/in"
  {
    printf 'L %s\n' "$(b64 D)"
    printf 'A %s\n' "$(b64 sh)" "$(b64 -c)" \
      "$(b64 "echo start >>$TRACE; sleep 60; echo end >>$TRACE")"
    echo GO
  } >&4
  wait_until started D start
  exec 4>&-
  wait "$pd" || rc=$?
  echo "$rc" >"$T/rc.d"
}

@test "P15 disconnection: code 130" {
  disconnect_scenario
  [ "$(cat "$T/rc.d")" = 130 ]
}

@test "P16 disconnection: command stopped" {
  disconnect_scenario
  [ "$(trace)" = "start " ]
}

# --- 9. owner killed with kill -9 -----------------------------------------------------------------

# The command outlives every deadline of the test: only runq can stop it.
orphan_scenario() {
  local sha po
  sha="$(pushed_head)"
  "$RUNQ" run --project toy --sha "$sha" --label O -- \
    sh -c "echo start O >>$TRACE; sleep 300; echo end O >>$TRACE" \
    >/dev/null 2>&1 3>&- &
  po=$!
  wait_until started O "start O"
  kill -9 "$po"
  wait "$po" 2>/dev/null || true
  [ -n "$(runq_procs)" ] # the orphan is there, and the probe of P18 sees it
  runq run --project toy --sha "$sha" -- sh -c "echo next >>$TRACE" >/dev/null 2>&1
}

@test "P17 orphan stopped before the next task runs" {
  orphan_scenario
  [ "$(trace)" = "start O next " ]
}

@test "P18 no orphan process left (command, guards)" {
  orphan_scenario
  wait_until no_runq_procs
}

# --- 10. timeout ----------------------------------------------------------------------------------

@test "P19 timeout: code 124" {
  local sha
  sha="$(pushed_head)"
  SPILLWAY_RUNQ_JOB_TIMEOUT=1 run runq run --project toy --sha "$sha" -- sleep 30
  [ "$status" -eq 124 ]
}

# --- 11. gate: refused requests -------------------------------------------------------------------

@test "P20 gate: free command refused" {
  run gate 'cat /etc/passwd'
  [ "$status" -eq 64 ]
}

@test "P21 gate: interactive session refused" {
  run gate ''
  [ "$status" -eq 64 ]
}

@test "P22 gate: injection in the request refused" {
  run gate "runq run toy x $(git rev-parse HEAD); id"
  [ "$status" -eq 64 ]
}

@test "P23 gate: repo path outside the zone refused" {
  run gate "git-receive-pack '../../etc.git'"
  [ "$status" -eq 64 ]
}

@test "P24 gate: reading the repo refused" {
  run gate "git-upload-pack 'toy.git'"
  [ "$status" -eq 64 ]
}

@test "P25 push to a branch refused, even after a task changed its git config (husky)" {
  # A task that sets core.hooksPath in its working directory must not disarm the bare repo's hook.
  remote -- git config core.hooksPath .husky/_ >/dev/null 2>&1
  run env GIT_SSH_COMMAND="$SPILLWAY_RUNQ_SSH" git push -q runner:toy.git HEAD:refs/heads/main
  [ "$status" -ne 0 ]
  [ -z "$(git -C "$SPILLWAY_RUNQ_HOME/repos/toy.git" for-each-ref refs/heads)" ]
}

@test "P26 task without a received snapshot refused" {
  # The commit is on the runner, but not under refs/runq/never-pushed.
  local sha
  sha="$(pushed_head)"
  run --separate-stderr runq run --project toy --job never-pushed --sha "$sha" -- true
  [ "$status" -eq 64 ]
  # shellcheck disable=SC2154 # $stderr is set by run --separate-stderr
  [[ "$stderr" == *"snapshot not received"* ]]
}

# --- 12. runner unreachable -----------------------------------------------------------------------

@test "P27 runner unreachable: code 69, nothing ran" {
  SPILLWAY_RUNQ_SSH=/bin/false run remote -- sh -c "echo ran >>$TRACE"
  [ "$status" -eq 69 ]
  [ ! -e "$TRACE" ]
}

# --- 13. history and refs -------------------------------------------------------------------------

@test "P28 history fed" {
  remote -- true 2>/dev/null
  remote -- sh -c 'exit 3' 2>/dev/null || true
  [ "$(wc -l <"$SPILLWAY_RUNQ_HOME/history.tsv")" -eq 2 ]
  [ "$(cut -f8,9 "$SPILLWAY_RUNQ_HOME/history.tsv" | tr '\t\n' ': ')" = "0:done 3:done " ]
}

@test "S5 the commit of a run is in its ticket, then in the history" {
  local sha
  sha="$(pushed_head)"
  # The task reads its own ticket.
  run runq run --project toy --sha "$sha" -- sh -c "cat '$SPILLWAY_RUNQ_HOME'/queue/tickets/*"
  [ "$status" -eq 0 ]
  grep -qx "sha=$sha" <<<"$output"
  [ "$(cut -f10 "$SPILLWAY_RUNQ_HOME/history.tsv")" = "$sha" ]
}

@test "P29 snapshot refs removed (task and base)" {
  git update-ref refs/remotes/origin/develop HEAD
  remote -- true 2>/dev/null
  remote -- sh -c 'exit 3' 2>/dev/null || true
  [ "$(git -C "$SPILLWAY_RUNQ_HOME/repos/toy.git" for-each-ref refs/runq | wc -l)" -eq 0 ]
}

# --- 13 bis. client base (origin/develop) ---------------------------------------------------------

# origin/develop at a "base" commit, then one more commit on top. Base sha in $BASE.
with_base() {
  git commit -q --allow-empty -m base
  git update-ref refs/remotes/origin/develop HEAD
  BASE="$(git rev-parse HEAD)"
  git commit -q --allow-empty -m work
}

@test "B1 base sent and set as origin/develop" {
  with_base
  run --separate-stderr remote -- git rev-parse --verify -q refs/remotes/origin/develop
  [ "$output" = "$BASE" ]
}

@test "B2 base history available (merge-base)" {
  with_base
  run --separate-stderr remote -- git merge-base HEAD origin/develop
  [ "$output" = "$BASE" ]
}

@test "B3 empty SPILLWAY_RUNQ_BASE: no base, the previous task's one removed" {
  with_base
  remote -- true 2>/dev/null
  SPILLWAY_RUNQ_BASE='' run --separate-stderr remote -- git for-each-ref refs/remotes
  [ "$status" -eq 0 ]
  [ -z "$output" ]
}

@test "B4 base missing on the client: the task starts without a base" {
  with_base
  remote -- true 2>/dev/null
  git update-ref -d refs/remotes/origin/develop
  run --separate-stderr remote -- sh -c 'git for-each-ref refs/remotes | wc -l'
  [ "$status" -eq 0 ]
  [ "$output" = 0 ]
}

@test "B5 invalid SPILLWAY_RUNQ_BASE: code 64" {
  SPILLWAY_RUNQ_BASE='../x' run remote -- true
  [ "$status" -eq 64 ]
}

@test "B6 base name on the runner set by SPILLWAY_RUNQ_BASE_REF" {
  with_base
  echo 'SPILLWAY_RUNQ_BASE_REF=upstream/main' >>"$SPILLWAY_RUNQ_HOME/projects/toy/project.conf"
  run --separate-stderr remote -- git rev-parse --verify -q refs/remotes/upstream/main
  [ "$output" = "$BASE" ]
}

# --- former names, without SPILLWAY_ --------------------------------------------------------------

former() { grep -c 'is deprecated' <<<"$stderr"; }

@test "N1 former names in the environment: used, with a warning" {
  local bin="$SPILLWAY_RUNQ_SSH" home="$SPILLWAY_RUNQ_HOME"
  unset SPILLWAY_RUNQ_HOST SPILLWAY_RUNQ_PROJECT SPILLWAY_RUNQ_SSH SPILLWAY_RUNQ_HOME
  RUNQ_HOST=runner RUNQ_PROJECT=toy RUNQ_SSH="$bin" RUNQ_HOME="$home" run --separate-stderr remote -- echo hello
  SPILLWAY_RUNQ_HOME="$home"
  [ "$status" -eq 0 ]; [ "$output" = hello ]
  # The gate warns once per connection: the push, then the run.
  [ "$(grep 'is deprecated' <<<"$stderr" | sort -u | wc -l)" -eq 4 ]; [ "$(former)" -eq 5 ]
}

@test "N2 former names in the config file: used, the environment and the new names win" {
  export SPILLWAY_RUNQ_CONFIG="$T/conf"
  unset SPILLWAY_RUNQ_PROJECT
  printf 'RUNQ_PROJECT=toy\nRUNQ_HOST=nobody\n' >"$T/conf"
  run --separate-stderr remote -- sh -c 'echo "$SPILLWAY_RUNQ_PROJECT $RUNQ_PROJECT"'
  [ "$status" -eq 0 ]; [ "$output" = "toy toy" ]
  [[ "$stderr" == *"RUNQ_PROJECT is deprecated, rename it to SPILLWAY_RUNQ_PROJECT"* ]]
  printf 'RUNQ_PROJECT=absent\nSPILLWAY_RUNQ_PROJECT=toy\n' >"$T/conf"
  run --separate-stderr remote -- true
  [ "$status" -eq 0 ]; [ "$(former)" -eq 0 ]
}

@test "N3 former RUNQ_BASE_REF in project.conf: used with a warning in the task's output" {
  git update-ref refs/remotes/origin/develop HEAD
  echo 'RUNQ_BASE_REF=upstream/main' >>"$SPILLWAY_RUNQ_HOME/projects/toy/project.conf"
  run remote -- git for-each-ref --format='%(refname)' refs/remotes
  [ "$status" -eq 0 ]
  [[ "$output" == *"refs/remotes/upstream/main"* ]]
  [ "$(grep -c 'RUNQ_BASE_REF is deprecated' <<<"$output")" -eq 1 ]
}

@test "N4 without its settings helper, each program stops with code 64, never 69" {
  local d="$T/alone" p; mkdir "$d"
  [ ! -e /usr/local/bin/spillway-settings ] || skip "installed on this machine"
  for p in "$REMOTE" "$RUNQ" "$GATE"; do
    cp "$p" "$d/"
    run "$d/$(basename "$p")" status 3>&-
    [ "$status" -eq 64 ]; [[ "$output" == *"spillway-settings missing"* ]]
  done
}

# --- installed by bootstrap.sh --------------------------------------------------------------------

@test "C1 the gate records the name of the client, else its address, and refuses another name" {
  local sha
  sha="$(pushed_head)"
  git push -q "$SPILLWAY_RUNQ_HOME/repos/toy.git" "HEAD:refs/runq/c1" "HEAD:refs/runq/c2" 2>/dev/null
  export SSH_CLIENT="192.0.2.1 0 22"
  printf 'A %s\nGO\n' "$(b64 true)" >"$T/in"
  # The input stays open while the run lasts, as with a client.
  (cat "$T/in"; sleep 5) | SSH_ORIGINAL_COMMAND="runq run toy c1 $sha" "$GATE" dev-1 3>&- &
  wait_until grep -qs "	c1	" "$SPILLWAY_RUNQ_HOME/history.tsv"
  (cat "$T/in"; sleep 5) | SSH_ORIGINAL_COMMAND="runq run toy c2 $sha" "$GATE" 3>&- &
  wait_until grep -qs "	c2	" "$SPILLWAY_RUNQ_HOME/history.tsv"
  [ "$(cut -f2,5 "$SPILLWAY_RUNQ_HOME/history.tsv")" = "c1	dev-1
c2	192.0.2.1" ]
  local bad
  for bad in 'a b' A ../x ''; do
    SSH_ORIGINAL_COMMAND="runq status" run "$GATE" "$bad"
    [ "$status" -eq 64 ]
  done
}

@test "C2 the state is where environment.conf says, unless the environment names another place" {
  echo "SPILLWAY_RUNQ_HOME=$T/state" >"$T/conf"
  export SPILLWAY_LIMITS_FILE="$T/conf"
  env -u SPILLWAY_RUNQ_HOME "$RUNQ" init demo 2>/dev/null
  [ -d "$T/state/repos/demo.git" ]
  SSH_ORIGINAL_COMMAND="git-receive-pack 'demo.git'" run env -u SPILLWAY_RUNQ_HOME "$GATE" </dev/null
  [[ "$output" != *"unknown project"* ]]
  "$RUNQ" init other 2>/dev/null
  [ -d "$SPILLWAY_RUNQ_HOME/repos/other.git" ]
}

@test "C3 other accounts read nothing of the queue; a run keeps the umask of the account" {
  umask 022
  export SPILLWAY_RUNQ_HOME="$T/fresh"
  "$RUNQ" init toy 2>/dev/null
  run --separate-stderr remote -- sh -c 'umask'
  [ "$output" = 0022 ]
  [ "$(stat -c %a "$SPILLWAY_RUNQ_HOME/queue/tickets" "$SPILLWAY_RUNQ_HOME"/logs/*.log "$SPILLWAY_RUNQ_HOME/history.tsv" | tr '\n' ' ')" = '750 640 640 ' ]
}

# --- settings of the project's definition ---------------------------------------------------------

# declare_toy <kind and value>...: E NAME=value, P argument, T content
declare_toy() {
  local item
  {
    for item in "$@"; do printf '%s %s\n' "${item%% *}" "$(b64 "${item#* }")"; done
    echo GO
  } | runq declare toy
}

@test "D1 declared variables, preparation command and .env, without a shell" {
  # shellcheck disable=SC2016
  declare_toy 'E NODE_ENV=test' 'E ODD=a "b" $(id) = c' 'P sh' 'P -c' \
    'P echo "$1" >prepare.trace' 'P x' 'P two  words; $HOME' $'T KEY=value\nOTHER=1'
  # shellcheck disable=SC2016
  run --separate-stderr remote -- sh -c 'cat .env; echo; cat prepare.trace; echo "$NODE_ENV|$ODD"'
  [ "$status" -eq 0 ]
  [ "$output" = 'KEY=value
OTHER=1
two  words; $HOME
test|a "b" $(id) = c' ]
}

@test "D2 what is written by hand on the runner is stronger; a new declaration replaces the former" {
  local p="$SPILLWAY_RUNQ_HOME/projects/toy"
  declare_toy 'E A=declared' 'E B=declared' 'P touch' 'P declared.trace' 'T FROM=definition'
  echo 'A=runner' >"$p/project.conf"
  echo 'FROM=runner' >"$p/dotenv"
  printf '#!/bin/sh\ntouch runner.trace\n' >"$p/prepare"; chmod +x "$p/prepare"
  # shellcheck disable=SC2016
  run --separate-stderr remote -- sh -c 'echo "$A $B"; cat .env; ls *.trace'
  [ "$output" = "runner declared
FROM=runner
runner.trace" ]
  declare_toy 'E A=again'
  grep -qx 'A=runner' "$p/project.conf"
  # shellcheck disable=SC2016
  run --separate-stderr remote -- sh -c 'echo "$A ${B-unset}"'
  [ "$output" = "runner unset" ]
}

@test "D3 invalid or cut off settings are refused and change nothing" {
  declare_toy 'E A=1'
  local file="$SPILLWAY_RUNQ_HOME/projects/toy/declared" before input
  before="$(cat "$file")"
  for input in "" "E $(b64 A=2)" $'X QQ==\nGO' $'E A=2\nGO' $'E QQ\nGO' "E $(b64 a=1)"$'\nGO' \
    "E $(b64 IFS=x)"$'\nGO' "E $(b64 BASH_ENV=x)"$'\nGO' "E $(b64 SPILLWAY_X=1)"$'\nGO' $'T QQ==\nT QQ==\nGO'; do
    run runq declare toy <<<"$input"
    [ "$status" -eq 64 ] || { echo "accepted: $input"; return 1; }
  done
  run runq declare ../toy <<<GO; [ "$status" -eq 64 ]
  run runq declare toy < <(printf 'E '; head -c 1100000 /dev/zero | tr '\0' A; printf '\nGO\n')
  [ "$status" -eq 64 ]
  [ "$(cat "$file")" = "$before" ]
  [ "$(ls "$SPILLWAY_RUNQ_HOME/projects/toy" | tr '\n' ' ')" = "declared project.conf " ]
}

@test "D4 a client declares a new project, then runs in it" {
  export SPILLWAY_RUNQ_PROJECT=fresh
  run remote -- true
  [ "$status" -eq 69 ]
  printf 'E %s\nGO\n' "$(b64 A=1)" | remote declare fresh
  # shellcheck disable=SC2016
  run --separate-stderr remote -- sh -c 'echo "$A"'
  [ "$status" -eq 0 ]
  [ "$output" = 1 ]
  # Again, with other settings; the hook that only accepts snapshots is still there.
  printf 'E %s\nGO\n' "$(b64 A=2)" | remote declare fresh
  # shellcheck disable=SC2016
  run --separate-stderr remote -- sh -c 'echo "$A"'
  [ "$output" = 2 ]
  run git push -q "$SPILLWAY_RUNQ_HOME/repos/fresh.git" HEAD:refs/heads/main
  [ "$status" -ne 0 ]
}

@test "D5 gate: any other form of declaration is refused, and creates nothing" {
  local request
  for request in "runq declare" "runq declare ../x" "runq declare Fresh" "runq declare fresh x" \
    "runq declare fresh; id" $'runq declare fresh\nid' "runq init fresh" "runq declare  fresh"; do
    run gate "$request" <<<GO
    [ "$status" -eq 64 ] || { echo "accepted: $request"; return 1; }
  done
  run gate "runq declare fresh" </dev/null
  [ "$status" -eq 64 ]
  run gate "runq declare fresh" < <(printf 'E '; head -c 1100000 /dev/zero | tr '\0' A; printf '\nGO\n')
  [ "$status" -eq 64 ]
  [ "$(ls "$SPILLWAY_RUNQ_HOME/repos")" = toy.git ]
  [ "$(ls "$SPILLWAY_RUNQ_HOME/projects")" = toy ]
}

@test "D6 a declaration from a client leaves what is written by hand on the runner" {
  local p="$SPILLWAY_RUNQ_HOME/projects/toy"
  echo 'A=runner' >"$p/project.conf"
  printf 'E %s\nGO\n' "$(b64 A=client)" | remote declare toy
  grep -qx 'A=runner' "$p/project.conf"
  # shellcheck disable=SC2016
  run --separate-stderr remote -- sh -c 'echo "$A"'
  [ "$output" = runner ]
}

@test "D7 declare: runner unreachable is code 69, a wrong name 64" {
  printf '#!/bin/sh\nexit 255\n' >"$T/no-ssh"
  chmod +x "$T/no-ssh"
  SPILLWAY_RUNQ_SSH="$T/no-ssh" run remote declare toy <<<GO
  [ "$status" -eq 69 ]
  for name in "" Toy "a b"; do
    run remote declare $name <<<GO
    [ "$status" -eq 64 ]
  done
}

# declare_from <repository> <variable>: a client declares toy from this repository.
declare_from() {
  printf 'R %s\nE %s\nGO\n' "$(b64 "$1")" "$(b64 "$2")" | remote declare toy
}

@test "D8 a second repository with the same name is refused and changes nothing" {
  local p="$SPILLWAY_RUNQ_HOME/projects/toy" before
  declare_from github.com/jane/toy A=1
  [ "$(cat "$p/repository")" = github.com/jane/toy ]
  before="$(cat "$p/declared")"
  run declare_from github.com/john/toy A=2
  [ "$status" -eq 64 ]
  [[ "$output" == *"runs.project_name"*"github.com/jane/toy"*"github.com/john/toy"* ]]
  run remote declare toy <<<GO
  [ "$status" -eq 64 ]
  [ "$(cat "$p/declared")" = "$before" ]
  [ "$(cat "$p/repository")" = github.com/jane/toy ]
  # The repository itself still changes its settings.
  declare_from github.com/jane/toy A=3
  [ "$(cat "$p/declared")" = "E $(b64 A=3)" ]
}

@test "D9 a project without a repository takes the first one; the operator can have it forgotten" {
  local p="$SPILLWAY_RUNQ_HOME/projects/toy"
  declare_toy 'E A=1'
  [ ! -e "$p/repository" ]
  declare_from github.com/jane/toy A=2
  run declare_from github.com/jane/moved A=3
  [ "$status" -eq 64 ]
  run gate "runq forget toy"
  [ "$status" -eq 64 ]
  [ -e "$p/repository" ]
  runq forget toy
  declare_from github.com/jane/moved A=3
  [ "$(cat "$p/repository")" = github.com/jane/moved ]
  for name in "" ../toy nothing; do
    run runq forget "$name"
    [ "$status" -eq 64 ]
  done
}

@test "D10 an invalid repository is refused and creates nothing" {
  local value long
  long="github.com/$(printf 'a%.0s' {1..200})"
  for value in "" github.com github.com/ /jane/toy github.com/jane/../toy github.com//toy "github.com/jane/to y" \
    GitHub.com/jane/toy jane@github.com/jane/toy github.com:22/jane/toy $'github.com/jane/toy\nx' "$long"; do
    run remote declare fresh < <(printf 'R %s\nGO\n' "$(b64 "$value")")
    [ "$status" -eq 64 ] || { echo "accepted: $value"; return 1; }
  done
  value="$(b64 github.com/jane/toy)"
  run remote declare fresh < <(printf 'R %s\nR %s\nGO\n' "$value" "$value")
  [ "$status" -eq 64 ]
  [ ! -e "$SPILLWAY_RUNQ_HOME/projects/fresh" ]
  [ ! -e "$SPILLWAY_RUNQ_HOME/repos/fresh.git" ]
}

@test "D11 two repositories that declare the same name at the same time: one wins, whole" {
  local p="$SPILLWAY_RUNQ_HOME/projects/toy" n pids=() won=0
  for n in 1 2 3 4 5 6; do
    declare_from "github.com/jane/toy$n" "A=$n" >/dev/null 2>&1 &
    pids+=("$!")
  done
  for n in "${pids[@]}"; do if wait "$n"; then won=$((won + 1)); fi; done
  [ "$won" -eq 1 ]
  n="$(sed 's/.*toy//' "$p/repository")"
  [ "$(cat "$p/declared")" = "E $(b64 "A=$n")" ]
}
