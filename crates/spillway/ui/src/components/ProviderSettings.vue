<script setup lang="ts">
import { computed, ref } from "vue";

import type { DataClient } from "../data/client";
import type { Configuration, EnvironmentSnapshot, ModelMatrix, ProviderSettings } from "../data/types";
import { useLoad } from "../load";
import { installed, programs, starters } from "../provider-starters";
import { href, replace } from "../route";
import { configurationText, providerText, settingsText, text } from "../strings";
import ActionButton from "./ActionButton.vue";
import BaseBanner from "./BaseBanner.vue";
import BaseButton from "./BaseButton.vue";
import DataTable from "./DataTable.vue";
import EmptyState from "./EmptyState.vue";
import ProviderDialog from "./ProviderDialog.vue";
import RowMenu from "./RowMenu.vue";
import StatePill from "./StatePill.vue";

const props = defineProps<{
  client: DataClient;
  configuration: Configuration;
  environments: EnvironmentSnapshot[];
  /** Answers with what the test itself returned. */
  test: (provider?: string) => Promise<Configuration>;
  /** `new`, `new/<environment>/<starter>` or `edit/<environment>/<provider>`, as one part of the address. */
  part: string | null;
}>();

const rubric = href("configuration", "providers");
const to = (...words: string[]) => href("configuration", "providers", encodeURIComponent(words.join("/")));
/** The form that is open, if one is. */
const form = computed(() => {
  let [what, environment, name]: (string | undefined)[] = [];
  try {
    [what, environment, name] = decodeURIComponent(props.part ?? "").split("/");
  } catch {
    // A malformed address opens the list.
  }
  if (what === "new") return { environment, starter: name };
  return what === "edit" && environment && name ? { environment, provider: name } : null;
});

/** Where agents work, among what answers: a provider is declared there. */
const places = computed(() =>
  props.environments
    .filter((e) => e.status === "ok" && e.name !== null && (!e.info?.roles || e.info.roles.includes("dev")))
    .map((e) => e.name!),
);
const settings = useLoad(async () => {
  const read = places.value.map(async (name): Promise<[string, ProviderSettings | null]> => {
    // One from before these commands: its rows say what is known, and the form why it is refused.
    return [name, await props.client.providerSettings(name, programs).catch(() => null)];
  });
  return new Map(await Promise.all(read));
});
/** Installed there, and no provider of that name declared. */
const found = computed(() =>
  [...(settings.value ?? [])].flatMap(([environment, there]) =>
    starters.flatMap((starter) => {
      const path = there && installed(starter, there.found);
      const declared = there?.providers.some((p) => p.provider === starter.provider);
      return path && !declared ? [{ environment, starter, path }] : [];
    }),
  ),
);

const unanswered = computed(() => props.configuration.unanswered ?? []);
/** Why an environment gave nothing, as far as this workstation can tell. */
function cause(name: string): string {
  const known = props.environments.find((e) => e.name === name);
  return known && known.status !== "ok" ? configurationText.silent(name) : configurationText.refusedProviders(name);
}

const matrix = useLoad<ModelMatrix>(() => props.client.modelMatrix());
const levels = computed(() => new Map(matrix.value?.levels.map((l) => [l.number, l.meaning]) ?? []));

const placesOf = (provider: string) =>
  props.configuration.providers.filter((p) => p.provider === provider).map((p) => p.environment);
// An environment that did not answer may have declared it.
const known = computed(() => Boolean(matrix.value?.models.length) && unanswered.value.length === 0);
const orphans = computed(() =>
  known.value ? [...new Set(matrix.value!.models.map((m) => m.provider))].filter((p) => placesOf(p).length === 0) : [],
);
const idle = computed(() => {
  const declared = [...new Set(props.configuration.providers.map((p) => p.provider))];
  return matrix.value?.models.length ? declared.filter((p) => !matrix.value!.models.some((m) => m.provider === p)) : [];
});

/** How a provider is paid, as the matrix says it for its models. */
function access(provider: string): string {
  const kinds = new Set(matrix.value?.models.filter((m) => m.provider === provider).map((m) => m.access));
  const said = (["free", "subscription"] as const).filter((k) => kinds.has(k)).map((k) => configurationText.access[k]);
  return said.join(", ") || configurationText.unknownAccess;
}

/** On a remote environment, how root removes it. */
function byRoot(one: { provider: string; environment: string }): string | undefined {
  const there = settings.value?.get(one.environment);
  return there && !there.editable ? providerText.removeByRoot(one.provider, there.file) : undefined;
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
    if (!row) {
      const silent = answer.unanswered?.includes(one.environment);
      said.value = (silent ? configurationText.notAnswered : providerText.notDeclared)(one.provider, one.environment);
    }
    else if (row.responds === null) said.value = configurationText.noTestCommand(one.provider, one.environment);
    else said.value = configurationText.testedOn(one.provider, one.environment, row.responds);
  } catch (error) {
    said.value = text.actionFailed(error instanceof Error ? error.message : String(error));
  } finally {
    testing.value = false;
  }
}

async function saved(one: { provider: string; environment: string }): Promise<void> {
  replace(rubric);
  await run(one);
}
</script>

<template>
  <ProviderDialog
    v-if="form"
    :key="part!"
    :client="client"
    :environments="places"
    :matrix="matrix"
    v-bind="form"
    @close="replace(rubric)"
    @saved="saved"
  />
  <section :aria-label="providerText.statesTitle">
    <dl class="states">
      <div v-for="[state, meaning] in providerText.states" :key="state">
        <dt>{{ state }} :</dt>
        <dd>{{ meaning }}</dd>
      </div>
    </dl>
    <p class="detail">{{ providerText.statesNote }}</p>
  </section>
  <ul v-if="unanswered.length" :aria-label="configurationText.unansweredList">
    <li v-for="name in unanswered" :key="name">{{ cause(name) }}</li>
  </ul>
  <EmptyState v-if="configuration.providers.length === 0 && unanswered.length === 0" :title="providerText.noneTitle" :level="3">
    {{ providerText.none }}
    <template #actions><a class="btn primary" :href="to('new')">{{ providerText.add }}</a></template>
  </EmptyState>
  <p v-else class="actions"><a class="btn primary" :href="to('new')">{{ providerText.add }}</a></p>
  <template v-if="configuration.providers.length">
    <DataTable :caption="text.providersTable" :columns="text.providerColumns">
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
          <RowMenu v-if="settings?.get(one.environment)" :label="providerText.more(one.provider, one.environment)">
            <a class="btn" :href="to('edit', one.environment, one.provider)" :aria-label="providerText.editName(one.provider, one.environment)">{{ providerText.edit }}</a>
            <ActionButton
              :label="providerText.remove"
              :name="providerText.removeName(one.provider, one.environment)"
              :blocked="byRoot(one)"
              :done="providerText.removed(one.provider, one.environment)"
              :action="() => client.removeProvider(one.environment, one.provider)"
              :confirm="{ title: providerText.removeTitle(one.provider, one.environment), detail: providerText.removeDetail, tone: 'danger' }"
            />
          </RowMenu>
        </td>
      </tr>
    </DataTable>
    <p><BaseButton :unavailable="testing" @click="run()">{{ text.testProviders }}</BaseButton></p>
  </template>
  <p role="status" class="detail">{{ said }}</p>
  <template v-if="found.length">
    <h3>{{ providerText.foundTitle }}</h3>
    <ul class="found">
      <li v-for="{ environment, starter, path } in found" :key="`${environment}/${starter.id}`">
        {{ providerText.foundOn(starter.label, environment, path) }}
        <a class="btn" :href="to('new', environment, starter.id)" :aria-label="providerText.declareName(starter.label, environment)">{{ providerText.declare }}</a>
      </li>
    </ul>
  </template>
  <p class="detail">{{ settingsText.subscriptions }}</p>

  <h3>{{ configurationText.matrixTitle }}</h3>
  <p class="detail">{{ configurationText.matrixNote }} {{ configurationText.matrixSource }}</p>
  <p v-if="matrix === null" role="alert">{{ configurationText.matrixFailed }}</p>
  <p v-else-if="matrix?.problem" class="detail">{{ configurationText.matrixRefused(matrix.problem) }}</p>
  <p v-else-if="matrix && matrix.models.length === 0" class="detail">{{ configurationText.noMatrix }}</p>
  <BaseBanner v-if="orphans.length" as="p" severity="warning">{{ providerText.modelsWithout(orphans) }}</BaseBanner>
  <BaseBanner v-if="idle.length" as="p" severity="info">{{ providerText.providersWithout(idle) }}</BaseBanner>
  <DataTable v-if="matrix && !matrix.problem && matrix.models.length" :caption="configurationText.matrixTitle" :columns="configurationText.matrixColumns">
    <tr v-for="(model, index) in matrix.models" :key="index">
      <td>{{ model.level }} · {{ levels.get(model.level) }}</td>
      <th scope="row" class="mono">
        {{ model.id }}
        <span v-if="model.lane === 'single'" class="detail">{{ configurationText.singleCall }}</span>
      </th>
      <td>
        {{ model.provider }}
        <span v-if="placesOf(model.provider).length" class="detail">{{ providerText.declaredOn(placesOf(model.provider)) }}</span>
        <span v-else-if="known" class="reason">{{ providerText.nowhere }}</span>
      </td>
      <td>
        {{ configurationText.access[model.access] }}
        <span v-if="model.validation" class="detail">{{ configurationText.onValidation }}</span>
      </td>
      <td>{{ model.private_code ? providerText.privateAllowed : providerText.privateForbidden }}</td>
    </tr>
  </DataTable>
</template>

<style scoped>
.states {
  display: grid;
  gap: 4px;
  margin: 0 0 8px;
}

.states div {
  display: flex;
  flex-wrap: wrap;
  gap: 0 8px;
}

.states dt {
  font-weight: 600;
}

.states dd {
  margin: 0;
}

.found {
  display: grid;
  gap: 8px;
  padding: 0;
  list-style: none;
}

.found li {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}
</style>
