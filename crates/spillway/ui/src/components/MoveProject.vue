<script setup lang="ts">
// Where the orchestrator of a project runs: the current place, and those it can move to.
import type { DataClient } from "../data/client";
import { orchestratorText, text } from "../strings";
import ActionButton from "./ActionButton.vue";

defineProps<{
  client: DataClient;
  project: string;
  from: string;
  /** The other orchestrators that run. */
  targets: string[];
}>();

const where = (environment: string) =>
  environment === "local" ? text.workstation : text.serviceOn(environment);
</script>

<template>
  <div class="place">
    <span class="place-label">{{ orchestratorText.place }}</span>
    <div class="segments" role="group" :aria-label="orchestratorText.placeName(project)">
      <button type="button" aria-pressed="true">{{ where(from) }}</button>
      <ActionButton
        v-for="to in targets"
        :key="to"
        :label="where(to)"
        :name="orchestratorText.moveTo(where(to), project)"
        :done="text.moved(project, to)"
        :confirm="{ title: text.moveTitle(project, to), detail: text.moveDetail, action: text.move(project) }"
        :action="() => client.moveProject(project, from, to)"
      />
    </div>
    <p class="detail">{{ orchestratorText.one }}</p>
  </div>
</template>
