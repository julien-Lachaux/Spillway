<script setup lang="ts">
// Declares a provider of agents on an environment, or changes one: a form, then what will be run
// and written, as the environment itself says it. On a remote environment the file is root's: this
// only gives what root writes.
import { computed, nextTick, reactive, ref, shallowRef, useId, useTemplateRef, watch } from "vue";

import { usePerform } from "../actions";
import type { DataClient } from "../data/client";
import type { DescribedProvider, ModelMatrix, ProviderChange, ProviderSettings, WantedProvider } from "../data/types";
import { explain, type Explained } from "../failure";
import { freedoms, installed, programs, starters } from "../provider-starters";
import { providerText as words, text } from "../strings";
import BaseBanner from "./BaseBanner.vue";
import BaseButton from "./BaseButton.vue";
import CheckBox from "./CheckBox.vue";
import ChoiceCard from "./ChoiceCard.vue";
import CopyButton from "./CopyButton.vue";
import DialogAction from "./DialogAction.vue";
import FailureNote from "./FailureNote.vue";
import FormDialog from "./FormDialog.vue";
import FormField from "./FormField.vue";
import SelectBox from "./SelectBox.vue";
import TextInput from "./TextInput.vue";

const OTHER = "other";

const props = defineProps<{
  client: DataClient;
  /** Those that answer and where agents work. */
  environments: string[];
  /** `null`: it could not be read. */
  matrix: ModelMatrix | null | undefined;
  /** Where to start: an environment, and the starter for a tool found there. */
  environment?: string;
  starter?: string;
  /** The provider to change; without it, a new one. */
  provider?: string;
}>();
const emit = defineEmits<{ close: []; saved: [on: { provider: string; environment: string }] }>();

const perform = usePerform();
const formId = useId();
const summary = useTemplateRef<HTMLElement>("summary");
const form = useTemplateRef<HTMLFormElement>("form");

const environment = ref(props.environments.find((e) => e === props.environment) ?? props.environments[0] ?? "");
const settings = shallowRef<ProviderSettings>();
const tool = ref(props.starter ?? starters[0]!.id);
const starter = computed(() => (props.provider ? undefined : starters.find((s) => s.id === tool.value)));

const empty = { name: "", command: "", test: "", quota: "", note: "", program: "", inside: "", variable: "", domains: "" };
const typed = reactive({ ...empty });
/** What was typed as the name of a model for the tool, by its identifier. */
const names = ref<Record<string, string>>({});
const isolated = ref(false);
const key = ref("");
const wrong = ref<Partial<Record<"name" | "command" | "program" | "key", string>>>({});

const change = shallowRef<{ wanted: WantedProvider; written: ProviderChange }>();
const busy = ref(false);
const failure = shallowRef<Explained | null>(null);

const lines = (value: string) =>
  value
    .split("\n")
    .map((line) => line.trim())
    .filter(Boolean);
const orNull = (value: string) => value.trim() || null;

const before = computed<DescribedProvider | undefined>(() => settings.value?.providers.find((p) => p.provider === props.provider));
const models = computed(() => props.matrix?.models.filter((m) => m.provider === typed.name.trim()) ?? []);
/** Once each: a model may be there for two kinds of work. */
const ids = computed(() => [...new Map(models.value.map((m) => [m.id, m])).values()]);
const nameOf = (id: string) => names.value[id] ?? starter.value?.model(id) ?? "";
const unnamed = computed(() => (starter.value?.names ? ids.value.filter((m) => !nameOf(m.id).trim()).length : 0));
const keyFile = computed(() => {
  const kept = before.value?.container?.key_file;
  return kept && !key.value ? kept : `${settings.value?.keys_folder}/${typed.name.trim()}`;
});
const path = (one: (typeof starters)[number]) => installed(one, settings.value?.found ?? []);

function fill(): void {
  const now = settings.value;
  if (!now) return;
  const from = before.value;
  names.value = { ...from?.models };
  key.value = "";
  wrong.value = {};
  failure.value = null;
  isolated.value = Boolean(from?.container);
  Object.assign(typed, empty);
  if (from) {
    typed.name = from.provider;
    typed.command = from.command.join("\n");
    typed.test = from.test?.join("\n") ?? "";
    typed.quota = from.quota ?? "";
    typed.note = from.note ?? "";
    typed.program = from.container?.program ?? "";
    typed.inside = from.container?.command.join("\n") ?? "";
    typed.variable = from.container?.key ?? "";
  } else if (starter.value) {
    const one = starter.value;
    const program = path(one) ?? one.programs[0]!;
    typed.name = one.provider;
    typed.command = [program, ...one.command].join("\n");
    typed.test = [program, ...one.test].join("\n");
    typed.program = path(one) ?? "";
    typed.inside = ["/agent", ...one.isolated].join("\n");
    typed.variable = one.key;
    typed.domains = one.domains.join("\n");
  }
}

watch(
  environment,
  async (name, _, onCleanup) => {
    let stale = false;
    onCleanup(() => (stale = true));
    settings.value = undefined;
    failure.value = null;
    if (!name) return;
    try {
      const read = await props.client.providerSettings(name, programs);
      if (stale) return;
      settings.value = read;
      fill();
    } catch (error) {
      if (!stale) failure.value = explain(error);
    }
  },
  { immediate: true },
);
watch(tool, fill);

function check(): boolean {
  const name = typed.name.trim();
  const found: typeof wrong.value = {};
  if (!/^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$/.test(name)) found.name = words.nameWrong;
  else if (!props.provider && settings.value?.providers.some((p) => p.provider === name)) found.name = words.nameTaken;
  if (!lines(typed.command).length) found.command = words.commandMissing;
  if (isolated.value && !typed.program.trim().match(/^(\/|~\/)/)) found.program = words.programWrong;
  const needsKey = isolated.value && settings.value?.editable && typed.variable.trim() !== "";
  if (needsKey && !key.value.trim() && !before.value?.container?.key_file) found.key = words.keyMissing;
  wrong.value = found;
  return Object.keys(found).length === 0;
}

function wanted(): WantedProvider {
  const test = lines(typed.test);
  // A model that left the matrix keeps its name; one without a name goes as it is.
  const all = { ...names.value, ...Object.fromEntries(ids.value.map((m) => [m.id, nameOf(m.id)])) };
  const variable = orNull(typed.variable);
  return {
    provider: typed.name.trim(),
    command: lines(typed.command),
    test: test.length ? test : null,
    models: Object.fromEntries(
      Object.entries(all)
        .map(([id, name]) => [id, name.trim()])
        .filter(([, name]) => name),
    ),
    quota: orNull(typed.quota),
    note: orNull(typed.note),
    container: isolated.value
      ? { program: typed.program.trim(), command: lines(typed.inside), key: variable, key_file: variable && keyFile.value }
      : null,
    domains: isolated.value ? lines(typed.domains) : [],
  };
}

async function review(): Promise<void> {
  if (busy.value || !settings.value) return;
  failure.value = null;
  if (!check()) {
    await nextTick();
    form.value?.querySelector<HTMLElement>("[aria-invalid]")?.focus();
    return;
  }
  busy.value = true;
  try {
    const asked = wanted();
    change.value = { wanted: asked, written: await props.client.saveProvider(environment.value, asked, false) };
    await nextTick();
    summary.value?.focus();
  } catch (error) {
    failure.value = explain(error);
  } finally {
    busy.value = false;
  }
}

async function back(): Promise<void> {
  change.value = undefined;
  failure.value = null;
  await nextTick();
  form.value?.querySelector<HTMLElement>("input, textarea, [role=combobox]")?.focus();
}

async function save(): Promise<void> {
  const asked = change.value?.wanted;
  if (busy.value || !asked) return;
  const on = { provider: asked.provider, environment: environment.value };
  // Root wrote it, or not: the list is read again, then tested.
  if (!settings.value?.editable) return emit("saved", on);
  busy.value = true;
  failure.value = null;
  try {
    await perform(async () => {
      // The key first: a provider that is written can be used.
      if (asked.container?.key && key.value.trim()) {
        await props.client.saveProviderKey(on.environment, on.provider, key.value.trim());
      }
      await props.client.saveProvider(on.environment, asked, true);
    }, words.saved(on.provider, on.environment));
    key.value = "";
    emit("saved", on);
  } catch (error) {
    failure.value = explain(error);
  } finally {
    busy.value = false;
  }
}

/** A word of a command line. The environment gives it: it must not become a command that root runs. */
const quoted = (word: string) => (/^[\w./-]+$/.test(word) ? word : `'${word.replaceAll("'", "'\\''")}'`);
/** The key goes from the keyboard to its file, through no argument and no history. */
const keyCommand = computed(() => {
  const group = settings.value?.account ? `"$(id -gn ${quoted(settings.value.account)})"` : "root";
  return `read -rs KEY && printf %s "$KEY" | sudo install -D -m 0640 -g ${group} /dev/stdin ${quoted(keyFile.value)}; unset KEY`;
});
</script>

<template>
  <FormDialog :title="provider ? words.editTitle(provider) : words.addTitle" @close="emit('close')">
    <p v-if="environments.length === 0">{{ words.noEnvironment }}</p>
    <p v-else-if="provider && settings && !before" role="alert">{{ words.notDeclared(provider, environment) }}</p>

    <!-- Kept under the review: going back finds what was typed. -->
    <form v-else v-show="!change" :id="formId" ref="form" class="form" novalidate @submit.prevent="review">
      <p v-if="provider" class="detail">{{ words.environment }} : {{ environment }}</p>
      <FormField v-else :label="words.environment" v-slot="field">
        <SelectBox v-bind="field" v-model="environment" :options="environments.map((e) => ({ value: e, label: e }))" />
      </FormField>

      <p v-if="!settings && !failure" role="status" class="detail">{{ words.reading }}</p>
      <template v-if="settings">
        <fieldset v-if="!provider" class="choices">
          <legend>{{ words.tool }}</legend>
          <ChoiceCard v-for="one in starters" :key="one.id" v-model="tool" name="tool" :value="one.id">
            {{ one.label }}
            <span class="detail">{{ path(one) ? words.installedAt(path(one)!) : words.notInstalled(environment) }}</span>
          </ChoiceCard>
          <ChoiceCard v-model="tool" name="tool" :value="OTHER">
            {{ words.other }}
            <span class="detail">{{ words.otherDetail }}</span>
          </ChoiceCard>
        </fieldset>

        <FormField v-if="!provider" :label="words.name" :hint="words.nameHint" :error="wrong.name" quiet v-slot="field">
          <TextInput v-bind="field" v-model="typed.name" autocomplete="off" spellcheck="false" />
        </FormField>
        <FormField :label="words.command" :hint="words.commandHint" :error="wrong.command" quiet v-slot="field">
          <TextInput v-bind="field" v-model="typed.command" multiline class="mono" rows="6" spellcheck="false" />
        </FormField>
        <FormField :label="words.test" :hint="words.testHint" v-slot="field">
          <TextInput v-bind="field" v-model="typed.test" multiline class="mono" rows="3" spellcheck="false" />
        </FormField>

        <h2>{{ words.models }}</h2>
        <p v-if="ids.length === 0" class="detail">{{ words.noModel }}</p>
        <template v-else>
          <p class="detail">
            {{ words.modelsNote }}
            <template v-if="starter?.names">{{ words.modelsNames }} <code>{{ starter.names }}</code></template>
          </p>
          <template v-for="model in ids" :key="model.id">
            <FormField :label="words.modelName(model.id)" :hint="model.private_code ? undefined : words.neverPrivate" v-slot="field">
              <TextInput
                v-bind="field"
                :model-value="nameOf(model.id)"
                class="mono"
                autocomplete="off"
                spellcheck="false"
                @update:model-value="names[model.id] = $event ?? ''"
              />
            </FormField>
          </template>
          <BaseBanner v-if="unnamed" as="p" severity="warning">{{ words.modelsMissing(unnamed) }}</BaseBanner>
        </template>

        <FormField :label="words.quota" v-slot="field">
          <TextInput v-bind="field" v-model="typed.quota" maxlength="200" autocomplete="off" />
        </FormField>
        <FormField :label="words.note" v-slot="field">
          <TextInput v-bind="field" v-model="typed.note" maxlength="200" autocomplete="off" />
        </FormField>

        <CheckBox v-model="isolated" :aria-describedby="`${formId}-isolated`">{{ words.isolated }}</CheckBox>
        <p :id="`${formId}-isolated`" class="detail">{{ words.isolatedNote }}</p>
        <template v-if="isolated">
          <FormField :label="words.program" :hint="words.programHint" :error="wrong.program" quiet v-slot="field">
            <TextInput v-bind="field" v-model="typed.program" class="mono" autocomplete="off" spellcheck="false" />
          </FormField>
          <FormField :label="words.insideCommand" v-slot="field">
            <TextInput v-bind="field" v-model="typed.inside" multiline class="mono" rows="4" spellcheck="false" />
          </FormField>
          <FormField :label="words.keyVariable" :hint="words.keyVariableHint" v-slot="field">
            <TextInput v-bind="field" v-model="typed.variable" class="mono" autocomplete="off" spellcheck="false" />
          </FormField>
          <template v-if="typed.variable.trim()">
            <p v-if="!settings.editable" class="detail">{{ words.keyByRoot(keyFile) }}</p>
            <FormField
              v-else
              :label="words.key"
              :hint="[before?.container?.key_file && words.keyKept, starter?.keyFrom, words.keyHint(keyFile)].filter(Boolean).join(' ')"
              :error="wrong.key"
              quiet
              v-slot="field"
            >
              <TextInput v-bind="field" v-model="key" type="password" autocomplete="off" />
            </FormField>
          </template>
          <FormField
            :label="words.domains"
            :hint="settings.domains.length ? `${words.domainsHint} ${words.domainsNow(settings.domains)}` : words.domainsHint"
            v-slot="field"
          >
            <TextInput v-bind="field" v-model="typed.domains" multiline class="mono" rows="2" spellcheck="false" />
          </FormField>
        </template>
      </template>
      <DialogAction v-if="settings && !change">
        <BaseButton type="submit" look="primary" :form="formId" :unavailable="busy">{{ words.review }}</BaseButton>
      </DialogAction>
    </form>

    <div v-if="change && settings">
      <h2 ref="summary" tabindex="-1">{{ words.reviewTitle }}</h2>
      <h3>{{ words.runs }}</h3>
      <pre class="log" tabindex="0" :aria-label="words.runs">{{ change.wanted.command.join("\n") }}</pre>
      <BaseBanner v-if="freedoms(change.wanted.command).length" as="p" severity="warning">
        {{ words.runsFreely(freedoms(change.wanted.command)) }}
      </BaseBanner>
      <p class="detail">{{ words.runsWith }}</p>
      <template v-if="change.wanted.test">
        <h3>{{ words.tests }}</h3>
        <pre class="log" tabindex="0" :aria-label="words.tests">{{ change.wanted.test.join("\n") }}</pre>
      </template>

      <template v-if="settings.editable">
        <h3>{{ words.written(change.written.file) }}</h3>
        <pre class="log" tabindex="0" :aria-label="words.written(change.written.file)">{{ change.written.section }}</pre>
        <p class="detail">{{ words.otherLines }}</p>
        <p v-if="change.written.egress">{{ words.opens(change.written.domains_added, change.written.egress_file) }}</p>
        <p v-if="key && change.wanted.container?.key">{{ words.keyWritten(keyFile, change.wanted.container.key) }}</p>
      </template>

      <template v-else>
        <h3>{{ words.rootTitle }}</h3>
        <p>{{ words.rootWhy }}</p>
        <ol class="root-steps">
          <li>
            {{ words.rootFile(change.written.file) }}
            <pre class="log" tabindex="0" :aria-label="words.copyCommand">sudoedit {{ quoted(change.written.file) }}</pre>
            <pre class="log" tabindex="0" :aria-label="words.copySection">{{ change.written.section }}</pre>
            <CopyButton :value="change.written.section" :label="`${text.copy} ${words.copySection}`" />
          </li>
          <li v-if="change.written.egress">
            {{ words.rootEgress(change.written.egress_file) }}
            <pre class="log" tabindex="0" :aria-label="words.copyList">{{ change.written.egress }}</pre>
            <CopyButton :value="change.written.egress" :label="`${text.copy} ${words.copyList}`" />
          </li>
          <li v-if="change.wanted.container?.key">
            {{ words.rootKey }}
            <span v-if="starter">{{ starter.keyFrom }}</span>
            <pre class="log" tabindex="0" :aria-label="words.copyCommand">{{ keyCommand }}</pre>
            <CopyButton :value="keyCommand" :label="`${text.copy} ${words.copyCommand}`" />
          </li>
        </ol>
      </template>
      <DialogAction>
        <template #back><BaseButton :unavailable="busy" @click="back">{{ words.back }}</BaseButton></template>
        <BaseButton look="primary" :unavailable="busy" @click="save">{{ settings.editable ? words.save : words.pasted }}</BaseButton>
      </DialogAction>
    </div>

    <p role="status" class="detail">{{ busy && change ? words.saving : "" }}</p>
    <p v-if="failure && !settings">{{ words.unreadable }}</p>
    <FailureNote v-if="failure" :failure="failure" />
  </FormDialog>
</template>

<style scoped>
h2 {
  margin: 22px 0 6px;
  font-size: 14px;
}

h3 {
  margin: 16px 0 6px;
  font-size: 13px;
}

legend {
  margin-bottom: 6px;
  padding: 0;
}

.root-steps {
  display: grid;
  gap: 14px;
  padding-left: 1.25rem;
}

.root-steps .log {
  margin: 6px 0;
}
</style>
