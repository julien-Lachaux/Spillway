<script setup lang="ts">
import { computed, ref } from "vue";

import GithubSettings from "../components/GithubSettings.vue";
import KeyEditor from "../components/KeyEditor.vue";
import LimitSettings from "../components/LimitSettings.vue";
import ThresholdSettings from "../components/ThresholdSettings.vue";
import type { DataClient } from "../data/client";
import type { Configuration, EnvironmentSnapshot, Settings } from "../data/types";
import { environmentName } from "../model";
import { href } from "../route";
import { text } from "../strings";

const props = defineProps<{
  client: DataClient;
  configuration: Configuration;
  environments: EnvironmentSnapshot[];
  save: (change: Partial<Settings>) => Promise<void>;
  test: () => Promise<void>;
  /** The rubric shown. */
  item: string | null;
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

const items = ["github", "providers", "versions", "limits", "alerts", "shortcuts"] as const;
const shown = computed(() => items.find((i) => i === props.item) ?? "github");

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
  <div class="split">
    <nav class="sub-nav" :aria-label="text.rubricsLabel">
      <ul>
        <li v-for="name in items" :key="name">
          <a :href="href('configuration', name)" :aria-current="shown === name ? 'page' : undefined">{{ text.rubrics[name] }}</a>
        </li>
      </ul>
    </nav>
    <div class="pane">
      <section v-if="shown === 'github'" aria-labelledby="configuration-github">
        <h2 id="configuration-github" tabindex="-1">GitHub</h2>
        <GithubSettings :client="client" />
      </section>

      <section v-if="shown === 'providers'" aria-labelledby="configuration-providers">
        <h2 id="configuration-providers" tabindex="-1">{{ text.providersTitle }}</h2>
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

      <section v-if="shown === 'versions'" aria-labelledby="configuration-versions">
        <h2 id="configuration-versions" tabindex="-1">{{ text.versionsTitle }}</h2>
        <dl>
          <dt>{{ text.clientName }}</dt>
          <dd class="mono">{{ configuration.version }}</dd>
          <template v-for="environment in environments" :key="environmentName(environment)">
            <dt>{{ environmentName(environment) }}</dt>
            <dd class="mono">{{ environment.version ?? text.unknown }}</dd>
          </template>
        </dl>
      </section>

      <section v-if="shown === 'limits'" aria-labelledby="configuration-limits">
        <h2 id="configuration-limits" tabindex="-1">{{ text.rubrics.limits }}</h2>
        <LimitSettings :client="client" :environments="environments" />
      </section>

      <section v-if="shown === 'alerts'" aria-labelledby="configuration-alerts">
        <h2 id="configuration-alerts" tabindex="-1">{{ text.thresholdsTitle }}</h2>
        <ThresholdSettings :configuration="configuration" :environments="environments" :save="save" />
      </section>

      <section v-if="shown === 'shortcuts'" aria-labelledby="configuration-shortcuts">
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
    </div>
  </div>
</template>

<style scoped>
.split {
  display: flex;
  flex-wrap: wrap;
  align-items: flex-start;
  gap: 1.5rem;
}

.sub-nav {
  width: 12rem;
}

.sub-nav ul {
  margin: 0;
  padding: 0;
  list-style: none;
}

.sub-nav a {
  display: block;
  padding: 0.35rem 0.6rem;
}

.sub-nav a[aria-current="page"] {
  background: var(--color-accent-bg);
}

.pane {
  flex: 1;
  min-width: min(100%, 30rem);
}
</style>
