<script setup lang="ts">
import { ref } from "vue";

import type { Configuration, EnvironmentSnapshot } from "../data/types";
import { environmentName } from "../model";
import { screens } from "../route";
import { shortcuts } from "../shortcuts";
import { text } from "../strings";

const props = defineProps<{
  configuration: Configuration;
  environments: EnvironmentSnapshot[];
  save: (change: Pick<Configuration, "shortcuts_enabled">) => Promise<void>;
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
</script>

<template>
  <section aria-labelledby="configuration-shortcuts">
    <h2 id="configuration-shortcuts">{{ text.shortcutsTitle }}</h2>
    <p>
      <label>
        <input type="checkbox" :checked="configuration.shortcuts_enabled" @change="toggle" />
        {{ text.shortcutsEnabled }}
      </label>
    </p>
    <p v-if="failed" role="alert">{{ text.saveFailed }}</p>
    <div class="scroll" role="region" tabindex="0" :aria-label="text.shortcutsTable">
      <table>
        <caption class="visually-hidden">{{ text.shortcutsTable }}</caption>
        <thead>
          <tr><th v-for="column in text.shortcutColumns" :key="column" scope="col">{{ column }}</th></tr>
        </thead>
        <tbody>
          <tr v-for="screen in screens" :key="screen">
            <th scope="row">{{ text.sections[screen] }}</th>
            <td><kbd>{{ text.shortcut(shortcuts[screen]) }}</kbd></td>
          </tr>
        </tbody>
      </table>
    </div>
  </section>

  <section aria-labelledby="configuration-thresholds">
    <h2 id="configuration-thresholds">{{ text.thresholdsTitle }}</h2>
    <dl>
      <dt>{{ text.measure.cpu }}</dt>
      <dd>{{ text.percent(configuration.thresholds.cpu) }}</dd>
      <dt>{{ text.measure.memory }}</dt>
      <dd>{{ text.percent(configuration.thresholds.memory) }}</dd>
    </dl>
  </section>

  <section aria-labelledby="configuration-providers">
    <h2 id="configuration-providers">{{ text.providersTitle }}</h2>
    <p v-if="configuration.providers.length === 0" class="detail">{{ text.noProvider }}</p>
    <div v-else class="scroll" role="region" tabindex="0" :aria-label="text.providersTable">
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
            <td>{{ one.responds ? text.yes : text.no }}</td>
          </tr>
        </tbody>
      </table>
    </div>
  </section>

  <section aria-labelledby="configuration-versions">
    <h2 id="configuration-versions">{{ text.versionsTitle }}</h2>
    <dl>
      <template v-for="environment in environments" :key="environmentName(environment)">
        <dt>{{ environmentName(environment) }}</dt>
        <dd class="mono">{{ environment.version ?? text.unknown }}</dd>
      </template>
    </dl>
  </section>
</template>
