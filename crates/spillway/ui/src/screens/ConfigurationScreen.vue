<script setup lang="ts">
import { reactive, ref, useId, watch } from "vue";

import GithubSettings from "../components/GithubSettings.vue";
import KeyEditor from "../components/KeyEditor.vue";
import type { DataClient } from "../data/client";
import type { Configuration, EnvironmentSnapshot, Settings } from "../data/types";
import { environmentName } from "../model";
import { text } from "../strings";

const props = defineProps<{
  client: DataClient;
  configuration: Configuration;
  environments: EnvironmentSnapshot[];
  save: (change: Partial<Settings>) => Promise<void>;
  test: () => Promise<void>;
}>();

const failed = ref(false);

async function toggle(event: Event): Promise<void> {
  const box = event.target as HTMLInputElement;
  failed.value = false;
  try {
    await props.save({ shortcuts_enabled: box.checked });
  } catch {
    failed.value = true;
    box.checked = props.configuration.shortcuts_enabled;
  }
}

const id = useId();
const thresholds = reactive({ ...props.configuration.thresholds });
watch(
  () => props.configuration.thresholds,
  (saved) => Object.assign(thresholds, saved),
);
const thresholdsSaid = ref("");

async function saveThresholds(): Promise<void> {
  thresholdsSaid.value = "";
  try {
    await props.save({ thresholds: { ...thresholds } });
    thresholdsSaid.value = text.thresholdsSaved;
  } catch {
    thresholdsSaid.value = text.saveFailed;
  }
}

const testing = ref(false);
const testSaid = ref("");

async function testProviders(): Promise<void> {
  if (testing.value) return;
  testing.value = true;
  testSaid.value = "";
  try {
    await props.test();
    testSaid.value = text.providersTested;
  } catch (error) {
    testSaid.value = text.actionFailed(error instanceof Error ? error.message : String(error));
  } finally {
    testing.value = false;
  }
}

const responds = (value: boolean | null) => (value === null ? text.notTested : value ? text.yes : text.no);
</script>

<template>
  <section aria-labelledby="configuration-shortcuts">
    <h2 id="configuration-shortcuts" tabindex="-1">{{ text.shortcutsTitle }}</h2>
    <p>
      <label>
        <input type="checkbox" :checked="configuration.shortcuts_enabled" @change="toggle" />
        {{ text.shortcutsEnabled }}
      </label>
    </p>
    <p v-if="failed" role="alert">{{ text.saveFailed }}</p>
    <KeyEditor :chosen="configuration.shortcuts" :save="(shortcuts) => save({ shortcuts })" />
  </section>

  <section aria-labelledby="configuration-thresholds">
    <h2 id="configuration-thresholds">{{ text.thresholdsTitle }}</h2>
    <form class="form" @submit.prevent="saveThresholds">
      <template v-for="measure in (['cpu', 'memory'] as const)" :key="measure">
        <label :for="`${id}-${measure}`">{{ text.thresholdLabel(text.measure[measure]) }}</label>
        <input :id="`${id}-${measure}`" v-model.number="thresholds[measure]" type="number" min="1" max="100" step="1" required />
      </template>
      <p><button type="submit">{{ text.saveThresholds }}</button></p>
      <p role="status" class="detail">{{ thresholdsSaid }}</p>
    </form>
  </section>

  <section aria-labelledby="configuration-providers">
    <h2 id="configuration-providers">{{ text.providersTitle }}</h2>
    <p v-if="configuration.providers.length === 0" class="detail">{{ text.noProvider }}</p>
    <template v-else>
      <div class="scroll" role="region" tabindex="0" :aria-label="text.providersTable">
        <table>
          <caption class="visually-hidden">{{ text.providersTable }}</caption>
          <thead>
            <tr><th v-for="column in text.providerColumns" :key="column" scope="col">{{ column }}</th></tr>
          </thead>
          <tbody>
            <tr v-for="one in configuration.providers" :key="`${one.provider}/${one.environment}`">
              <th scope="row">{{ one.provider }}</th>
              <td>{{ one.environment }}</td>
              <td>{{ one.configured ? text.yes : text.no }}</td>
              <td>{{ responds(one.responds) }}</td>
            </tr>
          </tbody>
        </table>
      </div>
      <p><button type="button" :aria-disabled="testing" @click="testProviders">{{ text.testProviders }}</button></p>
      <p role="status" class="detail">{{ testSaid }}</p>
    </template>
  </section>

  <section aria-labelledby="configuration-github">
    <h2 id="configuration-github">GitHub</h2>
    <GithubSettings :client="client" />
  </section>

  <section aria-labelledby="configuration-versions">
    <h2 id="configuration-versions">{{ text.versionsTitle }}</h2>
    <dl>
      <dt>{{ text.clientName }}</dt>
      <dd class="mono">{{ configuration.version }}</dd>
      <template v-for="environment in environments" :key="environmentName(environment)">
        <dt>{{ environmentName(environment) }}</dt>
        <dd class="mono">{{ environment.version ?? text.unknown }}</dd>
      </template>
    </dl>
  </section>
</template>
