<script setup lang="ts">
import { computed, ref, useId } from "vue";

import type { Configuration, EnvironmentSnapshot, Settings } from "../data/types";
import { hasRole } from "../model";
import { configurationText, text } from "../strings";
import SelectBox from "./SelectBox.vue";

const props = defineProps<{
  configuration: Configuration;
  environments: EnvironmentSnapshot[];
  save: (change: Partial<Settings>) => Promise<void>;
}>();

const id = useId();
const said = ref("");
const failed = ref(false);
const chosen = computed(() => props.configuration.defaults ?? { orchestrator: "", execution: "" });

/** The choices, the stored one kept visible even when its environment no longer offers it. */
function options(first: string, names: string[], label: (name: string) => string, stored: string) {
  return [
    { value: "", label: first },
    ...names.map((name) => ({ value: name, label: label(name) })),
    ...(stored && !names.includes(stored) ? [{ value: stored, label: configurationText.notListed(stored) }] : []),
  ];
}
const named = computed(() => props.environments.flatMap((e) => (e.name === null ? [] : [{ name: e.name, e }])));
const orchestrators = computed(() =>
  options(
    text.workstation,
    // The workstation is the first choice already.
    named.value.filter(({ e }) => e.info?.kind !== "local" && hasRole(e, "orchestrator")).map((n) => n.name),
    configurationText.serviceOn,
    chosen.value.orchestrator,
  ),
);
const executions = computed(() =>
  options(
    configurationText.firstWithRoom,
    named.value.filter(({ e }) => hasRole(e, "dev")).map((n) => n.name),
    (name) => name,
    chosen.value.execution,
  ),
);

async function choose(key: "orchestrator" | "execution", value: string): Promise<void> {
  said.value = "";
  failed.value = false;
  try {
    await props.save({ defaults: { ...chosen.value, [key]: value } });
    said.value = configurationText.defaultSaved;
  } catch {
    failed.value = true;
  }
}
</script>

<template>
  <div class="form">
    <label :for="`${id}-orchestrator`">{{ configurationText.newProjectOrchestrator }}</label>
    <SelectBox
      :id="`${id}-orchestrator`"
      :model-value="chosen.orchestrator"
      :options="orchestrators"
      :aria-describedby="`${id}-orchestrator-hint`"
      @update:model-value="choose('orchestrator', $event)"
    />
    <p :id="`${id}-orchestrator-hint`" class="detail">{{ configurationText.newProjectHint }}</p>
    <label :for="`${id}-execution`">{{ configurationText.defaultExecution }}</label>
    <SelectBox
      :id="`${id}-execution`"
      :model-value="chosen.execution"
      :options="executions"
      @update:model-value="choose('execution', $event)"
    />
    <p role="status" class="detail">{{ said }}</p>
    <p v-if="failed" role="alert">{{ text.saveFailed }}</p>
  </div>
</template>
