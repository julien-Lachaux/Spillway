<script setup lang="ts">
// The orchestrator of this workstation, started and stopped here. It ends with the application.
import { computed, useId } from "vue";

import type { DataClient } from "../data/client";
import type { EnvironmentSnapshot, Orchestrator, TrackedTask } from "../data/types";
import { dateTime } from "../format";
import { isAtWork } from "../model";
import { ownOrchestratorText as words, text } from "../strings";
import ActionButton from "./ActionButton.vue";
import BaseCard from "./BaseCard.vue";
import StatePill from "./StatePill.vue";

const props = defineProps<{
  client: DataClient;
  environments: EnvironmentSnapshot[];
  /** `null`: they could not be read. */
  orchestrators: Orchestrator[] | null;
  tasks: TrackedTask[];
}>();

const id = useId();
const one = computed(() => props.orchestrators?.find((o) => o.environment === "local"));
/** Without its program, or with one that never ran, it is stopped. */
const state = computed(() => one.value?.state ?? (props.orchestrators ? "stopped" : "unknown"));
const blocked = computed(() => {
  const here = props.environments.find((e) => e.name === "local");
  if (!here || here.status === "absent") return words.absent;
  return here.status === "ok" ? undefined : words.silent;
});
const atWork = computed(() =>
  props.tasks.filter((t) => t.orchestrator === "local" && isAtWork(t.task)).map((t) => t.task.title),
);
</script>

<template>
  <BaseCard :aria-labelledby="id">
    <div class="card-head">
      <h2 :id="id">{{ words.title }}</h2>
      <StatePill :state="state === 'running' ? 'running' : 'stopped'">{{ text.orchestratorState[state] }}</StatePill>
    </div>
    <p>{{ words.about }}</p>
    <p class="detail">
      <template v-if="state !== 'running'">{{ words.first }}{{ " " }}</template>
      <template v-else-if="one?.since">{{ words.since(dateTime(one.since)) }}{{ " " }}</template>
      {{ words.stay }}
    </p>
    <p v-if="state === 'running' && !one?.own" class="detail">{{ words.elsewhere }}</p>
    <ActionButton
      v-else-if="state === 'running'"
      key="stop"
      :label="words.stop"
      :name="words.stopName"
      :done="words.stopped"
      :confirm="{
        title: words.stopTitle,
        detail: words.stopDetail,
        action: words.stop,
        list: atWork.length ? { heading: words.atWork, items: atWork } : undefined,
      }"
      :action="() => client.stopOrchestrator()"
    />
    <ActionButton
      v-else
      key="start"
      tone="primary"
      :label="words.start"
      :name="words.startName"
      :done="words.started"
      :blocked="blocked"
      :action="() => client.startOrchestrator()"
    />
  </BaseCard>
</template>
