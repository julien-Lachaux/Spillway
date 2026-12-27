<script setup lang="ts">
import { computed, ref } from "vue";

import type { DataClient } from "../data/client";
import type { Configuration, EnvironmentSnapshot, ModelMatrix } from "../data/types";
import { useLoad } from "../load";
import { configurationText, settingsText, text } from "../strings";
import BaseButton from "./BaseButton.vue";
import StatePill from "./StatePill.vue";

const props = defineProps<{
  client: DataClient;
  configuration: Configuration;
  environments: EnvironmentSnapshot[];
  /** Answers with what the test itself returned. */
  test: (provider?: string) => Promise<Configuration>;
}>();

const unanswered = computed(() => props.configuration.unanswered ?? []);
/** Why an environment gave nothing, as far as this workstation can tell. */
function cause(name: string): string {
  const known = props.environments.find((e) => e.name === name);
  return known && known.status !== "ok" ? configurationText.silent(name) : configurationText.refusedProviders(name);
}

const matrix = useLoad<ModelMatrix>(() => props.client.modelMatrix());
const levels = computed(() => new Map(matrix.value?.levels.map((l) => [l.number, l.meaning]) ?? []));

/** How a provider is paid, as the matrix says it for its models. */
function access(provider: string): string {
  const kinds = new Set(matrix.value?.models.filter((m) => m.provider === provider).map((m) => m.access));
  const said = (["free", "subscription"] as const).filter((k) => kinds.has(k)).map((k) => configurationText.access[k]);
  return said.join(", ") || configurationText.unknownAccess;
}

const testing = ref(false);
const said = ref("");

/** `one`: the row clicked. Without it, every provider is tested. */
async function run(one?: { provider: string; environment: string }): Promise<void> {
  if (testing.value) return;
  testing.value = true;
  said.value = "";
  try {
    const answer = await props.test(one?.provider);
    if (!one) {
      const missing = answer.unanswered ?? [];
      said.value = missing.length ? configurationText.testedExcept(missing) : text.providersTested;
      return;
    }
    // The command asks every environment: only the row clicked says how this one went.
    const row = answer.providers.find((p) => p.provider === one.provider && p.environment === one.environment);
    if (!row) said.value = configurationText.notAnswered(one.provider, one.environment);
    else if (row.responds === null) said.value = configurationText.noTestCommand(one.provider, one.environment);
    else said.value = configurationText.testedOn(one.provider, one.environment);
  } catch (error) {
    said.value = text.actionFailed(error instanceof Error ? error.message : String(error));
  } finally {
    testing.value = false;
  }
}
</script>

<template>
  <ul v-if="unanswered.length" :aria-label="configurationText.unansweredList">
    <li v-for="name in unanswered" :key="name">{{ cause(name) }}</li>
  </ul>
  <p v-if="configuration.providers.length === 0 && unanswered.length === 0" class="detail">{{ text.noProvider }}</p>
  <template v-if="configuration.providers.length">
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
            <td>{{ access(one.provider) }}</td>
            <td>{{ one.configured ? text.yes : text.no }}</td>
            <td>
              <span v-if="one.responds === null" class="detail">{{ text.notTested }}</span>
              <StatePill v-else :status="one.responds ? 'ok' : 'error'">{{ one.responds ? text.yes : text.no }}</StatePill>
            </td>
            <td>
              <template v-if="one.quota">{{ one.quota }}</template>
              <span v-else class="detail">{{ configurationText.noQuota }}</span>
            </td>
            <td class="detail">{{ one.note }}</td>
            <td>
              <BaseButton
                v-if="one.configured"
                :unavailable="testing"
                :name="configurationText.testName(one.provider, one.environment)"
                @click="run(one)"
              >
                {{ configurationText.test }}
              </BaseButton>
            </td>
          </tr>
        </tbody>
      </table>
    </div>
    <p><BaseButton :unavailable="testing" @click="run()">{{ text.testProviders }}</BaseButton></p>
    <p role="status" class="detail">{{ said }}</p>
  </template>
  <p class="detail">{{ settingsText.subscriptions }}</p>

  <h3>{{ configurationText.matrixTitle }}</h3>
  <p class="detail">{{ configurationText.matrixNote }} {{ configurationText.matrixSource }}</p>
  <p v-if="matrix === null" role="alert">{{ configurationText.matrixFailed }}</p>
  <p v-else-if="matrix?.problem" class="detail">{{ configurationText.matrixRefused(matrix.problem) }}</p>
  <p v-else-if="matrix && matrix.models.length === 0" class="detail">{{ configurationText.noMatrix }}</p>
  <div v-else-if="matrix" class="scroll" role="region" tabindex="0" :aria-label="configurationText.matrixTitle">
    <table>
      <caption class="visually-hidden">{{ configurationText.matrixTitle }}</caption>
      <thead>
        <tr><th v-for="column in configurationText.matrixColumns" :key="column" scope="col">{{ column }}</th></tr>
      </thead>
      <tbody>
        <tr v-for="(model, index) in matrix.models" :key="index">
          <td>{{ model.level }} · {{ levels.get(model.level) }}</td>
          <th scope="row" class="mono">
            {{ model.id }}
            <span v-if="model.lane === 'single'" class="detail">{{ configurationText.singleCall }}</span>
          </th>
          <td>{{ model.provider }}</td>
          <td>
            {{ configurationText.access[model.access] }}
            <span v-if="model.validation" class="detail">{{ configurationText.onValidation }}</span>
          </td>
        </tr>
      </tbody>
    </table>
  </div>
</template>
