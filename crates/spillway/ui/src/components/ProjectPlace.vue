<script setup lang="ts">
// Where the orchestrator of a project runs: the current place, those it can move to, and stopped.
import { computed, nextTick, ref, watch } from "vue";

import type { DataClient } from "../data/client";
import { orchestratorText, text } from "../strings";
import ActionButton from "./ActionButton.vue";
import BaseButton from "./BaseButton.vue";

const props = defineProps<{
  client: DataClient;
  project: string;
  from: string;
  /** Stopped alone: its orchestrator still has it. */
  stopped: boolean;
  /** The other orchestrators that run. */
  targets: string[];
  /** The titles of the tasks at work, which any change stops. */
  atWork: string[];
  /** Why nothing can be changed now. */
  blocked?: string;
}>();

const where = (environment: string) =>
  environment === "local" ? text.workstation : text.serviceOn(environment);
const current = computed(() => (props.stopped ? orchestratorText.stopped : where(props.from)));

function question(place: string, detail: string, agree: string, action: string, tone?: "danger") {
  const busy = props.atWork.length > 0;
  return {
    title: orchestratorText.switchTitle(props.project, place),
    detail,
    action,
    tone,
    list: busy
      ? { heading: orchestratorText.atWork(props.atWork.length), items: props.atWork }
      : undefined,
    agree: busy ? agree : undefined,
  };
}
const toPlace = (environment: string, detail: string) =>
  question(
    where(environment),
    `${detail} ${environment === "local" ? orchestratorText.onWorkstation : orchestratorText.asService}`,
    orchestratorText.agreeMove,
    orchestratorText.switch,
  );

/** The button that was pressed is gone once the place has changed: the focus goes to the new one. */
const group = ref<HTMLElement | null>(null);
watch(current, async () => {
  await nextTick();
  if (document.activeElement === document.body) {
    group.value?.querySelector<HTMLElement>("[aria-pressed=true]")?.focus();
  }
});
</script>

<template>
  <div class="place">
    <span class="place-label">{{ orchestratorText.place }}</span>
    <div ref="group" class="segments" role="group" :aria-label="orchestratorText.placeName(project)">
      <ActionButton
        v-if="stopped"
        :label="where(from)"
        :name="orchestratorText.startOn(where(from), project)"
        :done="orchestratorText.switched(project, where(from))"
        :blocked="blocked"
        :confirm="toPlace(from, orchestratorText.startDetail)"
        :action="() => client.startProject(from, project)"
      />
      <BaseButton v-else aria-pressed="true">{{ current }}</BaseButton>
      <ActionButton
        v-for="to in targets"
        :key="to"
        :label="where(to)"
        :name="orchestratorText.moveTo(where(to), project)"
        :done="orchestratorText.switched(project, where(to))"
        :confirm="toPlace(to, orchestratorText.moveDetail)"
        :action="() => client.moveProject(project, from, to)"
      />
      <BaseButton v-if="stopped" aria-pressed="true">{{ current }}</BaseButton>
      <ActionButton
        v-else
        :label="orchestratorText.stopped"
        :name="orchestratorText.stopName(project)"
        :done="orchestratorText.switched(project, orchestratorText.stopped)"
        :blocked="blocked"
        :confirm="
          question(orchestratorText.stopped, orchestratorText.stopDetail, orchestratorText.agreeStop, orchestratorText.stop, 'danger')
        "
        :action="() => client.stopProject(from, project, atWork.length > 0)"
      />
    </div>
    <p class="detail">{{ orchestratorText.one }}</p>
  </div>
</template>
