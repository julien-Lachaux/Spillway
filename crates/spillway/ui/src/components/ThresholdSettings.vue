<script setup lang="ts">
import { computed, reactive, ref, watch } from "vue";

import type { Configuration, EnvironmentSnapshot, Settings } from "../data/types";
import { text } from "../strings";
import BaseButton from "./BaseButton.vue";
import BaseCard from "./BaseCard.vue";
import FormField from "./FormField.vue";
import TextInput from "./TextInput.vue";

const props = defineProps<{
  configuration: Configuration;
  environments: EnvironmentSnapshot[];
  save: (change: Partial<Settings>) => Promise<void>;
}>();

const measures = ["cpu", "memory"] as const;
const global = reactive({ ...props.configuration.thresholds });
/** What is typed per environment; empty: the global threshold applies. */
const own = reactive<Record<string, { cpu: number | ""; memory: number | "" }>>({});
const names = computed(() => props.environments.flatMap((e) => (e.name === null ? [] : [e.name])));

watch(
  () => props.configuration,
  (saved) => {
    Object.assign(global, saved.thresholds);
    for (const name of names.value) {
      const kept = saved.environment_thresholds[name];
      own[name] = { cpu: kept?.cpu ?? "", memory: kept?.memory ?? "" };
    }
  },
  { immediate: true },
);

const said = ref("");
async function write(change: Partial<Settings>): Promise<void> {
  said.value = "";
  try {
    await props.save(change);
    said.value = text.thresholdsSaved;
  } catch {
    said.value = text.saveFailed;
  }
}

function writeOwn(name: string): Promise<void> {
  const all = { ...props.configuration.environment_thresholds };
  const typed = own[name]!;
  const kept = Object.fromEntries(measures.flatMap((m) => (typed[m] === "" ? [] : [[m, typed[m]]])));
  if (Object.keys(kept).length) all[name] = kept;
  else delete all[name];
  return write({ environment_thresholds: all });
}
</script>

<template>
  <p class="detail">{{ text.thresholdsNote }}</p>
  <BaseCard as="div" class="narrow">
    <h3>{{ text.globalThresholds }}</h3>
    <form class="inline-form" @submit.prevent="write({ thresholds: { ...global } })">
      <span v-for="measure in measures" :key="measure">
        <FormField :label="text.thresholdLabel(text.measure[measure])" v-slot="field">
          <TextInput v-bind="field" v-model="global[measure]" type="number" min="1" max="100" step="1" required />
        </FormField>
      </span>
      <BaseButton type="submit">{{ text.saveThresholds }}</BaseButton>
    </form>
  </BaseCard>
  <div v-if="names.length" class="scroll" role="region" tabindex="0" :aria-label="text.ownThresholds">
    <table>
      <caption class="visually-hidden">{{ text.ownThresholds }}</caption>
      <thead>
        <tr><th v-for="column in text.thresholdColumns" :key="column" scope="col">{{ column }}</th></tr>
      </thead>
      <tbody>
        <tr v-for="name in names" :key="name">
          <th scope="row">{{ name }}</th>
          <td v-for="measure in measures" :key="measure">
            <FormField :label="text.ownThresholdLabel(text.measure[measure], name)" label-hidden v-slot="field">
              <TextInput
                v-bind="field"
                v-model="own[name]![measure]"
                type="number"
                min="1"
                max="100"
                step="1"
                :placeholder="text.globalValue(configuration.thresholds[measure])"
              />
            </FormField>
          </td>
          <td><BaseButton :name="text.saveOwnName(name)" @click="writeOwn(name)">{{ text.saveOwn }}</BaseButton></td>
        </tr>
      </tbody>
    </table>
  </div>
  <p class="detail">{{ text.emptyFollows }}</p>
  <p role="status" class="detail">{{ said }}</p>
</template>
