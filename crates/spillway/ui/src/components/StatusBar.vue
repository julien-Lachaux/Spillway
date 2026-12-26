<script setup lang="ts">
import { computed } from "vue";

import type { DataClient } from "../data/client";
import type { EnvironmentSnapshot, TrackedTask } from "../data/types";
import { useLoad } from "../load";
import { environmentName, hasRole } from "../model";
import { environmentStatus, text } from "../strings";

const props = defineProps<{
  client: DataClient;
  environments: EnvironmentSnapshot[];
  tasks: TrackedTask[];
  /** The client's. */
  version: string | null;
}>();

/** Runs in progress on each runner whose answer is current. */
const runs = useLoad(async () => {
  const runners = props.environments.filter(
    (e) => e.name !== null && e.status === "ok" && hasRole(e, "runner"),
  );
  const answers = await Promise.all(
    runners.map(async (e) => {
      const reading = await props.client.listRuns(e.name!).catch(() => null);
      return reading && reading.observed_at === null
        ? ([[e.name!, reading.items.filter((r) => r.state === "running").length]] as const)
        : [];
    }),
  );
  return new Map<string, number>(answers.flat());
});

/** The load of an environment that answers; else its state. */
function said(environment: EnvironmentSnapshot): { load: string | null; runs: string | null; state: string | null } {
  const { status, info, workspaces, version } = environment;
  const state = (words: string) => ({ load: null, runs: null, state: words });
  if (status === "incompatible" && version) return state(text.statusVersion(version));
  if (status !== "ok") return state(environmentStatus[status].toLowerCase());
  const load =
    info && workspaces && hasRole(environment, "dev")
      ? `${workspaces.length}/${info.limits.max_workspaces}`
      : null;
  const running = runs.value?.get(environment.name ?? "");
  const busy = running === undefined ? null : text.statusRuns(running, info?.limits.max_runs ?? "?");
  return load || busy
    ? { load, runs: busy, state: null }
    : state(environmentStatus.ok.toLowerCase());
}
const lines = computed(() =>
  props.environments.map((e) => ({ name: environmentName(e), status: e.status, ...said(e) })),
);
const count = (state: string) => props.tasks.filter((t) => t.task.state === state).length;
const running = computed(() => count("running"));
const waiting = computed(() => count("waiting"));
</script>

<template>
  <footer class="statusbar" :aria-label="text.statusBar">
    <!-- One line: what a narrow window lacks room for scrolls, never the tally nor the version.
         Focused, the arrows scroll it and the long names are shown whole. -->
    <div class="envs" role="group" tabindex="0" :aria-label="text.sections.environments">
      <span v-for="line in lines" :key="line.name" class="env" :title="line.name">
        <span class="dot" :data-status="line.status" aria-hidden="true"></span>
        <span class="env-name">{{ line.name }}</span> <template v-if="line.load">{{ line.load }} <span class="visually-hidden">{{ text.workspacesUnit }} </span></template>{{ line.runs ?? line.state }}
      </span>
    </div>
    <span>{{ text.statusTasks(running, waiting) }}</span>
    <span v-if="version" class="client-version">{{ text.clientVersion(version) }}</span>
  </footer>
</template>
