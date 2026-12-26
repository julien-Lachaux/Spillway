<script setup lang="ts">
// The operator's own GitHub App: how to create it, then its client id, saved on this computer.
import { nextTick, onMounted, ref, useId, useTemplateRef } from "vue";

import type { DataClient } from "../data/client";
import type { GithubApp } from "../data/types";
import ErrorHelp from "../documentation/ErrorHelp.vue";
import { githubAppText, text } from "../strings";
import ActionButton from "./ActionButton.vue";

const props = defineProps<{ client: DataClient; heading: "h2" | "h3" }>();
/** Whether there is an app to link through. */
const emit = defineEmits<{ ready: [ready: boolean] }>();

/** `null`: not known yet. */
const app = ref<GithubApp | null>(null);
const editing = ref(false);
const typed = ref("");
const busy = ref(false);
const status = ref("");
const failure = ref<string | null>(null);
const id = useId();
const field = useTemplateRef("field");
const change = useTemplateRef("change");

function took(found: GithubApp): void {
  app.value = found;
  editing.value = found.client_id === null;
  emit("ready", found.client_id !== null);
}

async function edit(): Promise<void> {
  typed.value = app.value?.client_id ?? "";
  status.value = "";
  editing.value = true;
  await nextTick();
  field.value?.focus();
}

/** The form leaves with its buttons: the focus goes back to where it came from. */
async function leave(): Promise<void> {
  editing.value = false;
  failure.value = null;
  await nextTick();
  change.value?.focus();
}

async function save(): Promise<void> {
  if (busy.value) return;
  busy.value = true;
  failure.value = null;
  try {
    took(await props.client.saveGithubApp(typed.value.trim()));
    status.value = githubAppText.saved;
    await leave();
  } catch (error) {
    failure.value = error instanceof Error ? error.message : String(error);
  } finally {
    busy.value = false;
  }
}

onMounted(async () => {
  try {
    took(await props.client.githubApp());
  } catch (error) {
    failure.value = error instanceof Error ? error.message : String(error);
    // Saving a client id replaces a file that cannot be read.
    editing.value = true;
  }
});
</script>

<template>
  <section :aria-labelledby="`${id}-title`">
    <component :is="heading" :id="`${id}-title`">{{ githubAppText.title }}</component>
    <template v-if="editing">
      <p>{{ githubAppText.why }}</p>
      <ol>
        <li v-for="step in githubAppText.steps" :key="step">{{ step }}</li>
      </ol>
      <ActionButton :label="githubAppText.open" :done="githubAppText.opened" :action="() => client.openNewGithubApp()" />
      <form class="form" @submit.prevent="save">
        <label :for="`${id}-client`">{{ githubAppText.clientId }}</label>
        <input
          :id="`${id}-client`"
          ref="field"
          v-model="typed"
          type="text"
          required
          maxlength="100"
          autocomplete="off"
          spellcheck="false"
          :aria-describedby="`${id}-hint`"
        />
        <p :id="`${id}-hint`" class="detail">{{ githubAppText.hint }}</p>
        <p class="actions">
          <button type="submit" class="primary" :aria-disabled="busy">{{ githubAppText.save }}</button>
          <button v-if="app?.client_id" type="button" class="ghost" @click="leave">{{ text.cancel }}</button>
        </p>
      </form>
    </template>
    <template v-else-if="app?.client_id">
      <dl class="pairs">
        <dt>{{ githubAppText.clientId }}</dt>
        <dd class="mono">{{ app.client_id }}</dd>
      </dl>
      <p v-if="app.from_variable" class="detail">{{ githubAppText.fromVariable }}</p>
      <p v-else><button ref="change" type="button" @click="edit">{{ githubAppText.change }}</button></p>
    </template>
    <p role="status">{{ status }}</p>
    <p v-if="failure" role="alert" class="reason">{{ text.actionFailed(failure) }} <ErrorHelp :error="failure" /></p>
  </section>
</template>
