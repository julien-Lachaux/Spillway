<script setup lang="ts">
import { computed, onMounted, onUnmounted, useTemplateRef } from "vue";

import type { EnvironmentSnapshot, TrackedTask } from "../data/types";
import { environmentName, hasRole } from "../model";
import { environmentStatus, text } from "../strings";

const props = defineProps<{
  environments: EnvironmentSnapshot[];
  tasks: TrackedTask[];
  /** The client's. */
  version: string | null;
}>();

/** The load of an environment that answers; else its state. */
function said(environment: EnvironmentSnapshot): string {
  const { status, info, workspaces } = environment;
  if (status !== "ok") return environmentStatus[status].toLowerCase();
  if (!info || !workspaces || !hasRole(environment, "dev")) {
    return environmentStatus.ok.toLowerCase();
  }
  return text.load(workspaces.length, info.limits.max_workspaces);
}
const count = (state: string) => props.tasks.filter((t) => t.task.state === state).length;
const running = computed(() => count("running"));
const waiting = computed(() => count("waiting"));

const bar = useTemplateRef("bar");
/** WebKit holds a control behind the bar as visible, and does not scroll to it. */
function reveal(event: FocusEvent): void {
  const element = event.target;
  if (!(element instanceof HTMLElement) || !element.closest("main")) return;
  requestAnimationFrame(() => {
    if (!bar.value) return;
    const box = element.getBoundingClientRect();
    const hidden = box.bottom - bar.value.getBoundingClientRect().top;
    // Never so far that the top of a tall control leaves the window.
    if (hidden > 0) window.scrollBy(0, Math.min(hidden + 8, box.top));
  });
}
onMounted(() => document.addEventListener("focusin", reveal));
onUnmounted(() => document.removeEventListener("focusin", reveal));
</script>

<template>
  <footer ref="bar" class="statusbar" :aria-label="text.statusBar">
    <span v-for="environment in environments" :key="environmentName(environment)">
      <span class="dot" :data-status="environment.status" aria-hidden="true"></span>
      {{ environmentName(environment) }} : {{ said(environment) }}
    </span>
    <span>{{ text.statusTasks(running, waiting) }}</span>
    <span v-if="version" class="client-version">{{ text.clientVersion(version) }}</span>
  </footer>
</template>
