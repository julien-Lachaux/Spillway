<script setup lang="ts">
// A state: a sign and a word in its colour. Give the one property that says what the state is of.
import type { EnvironmentStatus, RunState, TaskState, WorkspaceState } from "../data/types";

defineProps<{
  severity?: "ok" | "warning" | "danger" | "none";
  status?: EnvironmentStatus;
  state?: WorkspaceState;
  run?: RunState;
  task?: TaskState;
}>();
</script>

<template>
  <span class="badge" :data-severity="severity" :data-status="status" :data-state="state" :data-run="run" :data-task="task"><slot /></span>
</template>
