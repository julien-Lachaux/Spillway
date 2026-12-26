<script setup lang="ts">
import { onMounted, onUnmounted, ref, useId } from "vue";

import CopyButton from "../components/CopyButton.vue";
import type { DataClient } from "../data/client";
import type { GithubCode } from "../data/types";
import { href } from "../route";
import { text } from "../strings";

const props = defineProps<{ client: DataClient }>();

/** `undefined`: not known yet. */
const login = ref<string | null | undefined>(undefined);
const code = ref<GithubCode | null>(null);
const clientId = ref("");
const busy = ref(false);
const status = ref(text.githubChecking);
const failure = ref<string | null>(null);
const id = useId();
let timer: ReturnType<typeof setTimeout> | undefined;
let left = false;

function failed(error: unknown): void {
  code.value = null;
  status.value = "";
  failure.value = error instanceof Error ? error.message : String(error);
}

function linked(account: string): void {
  login.value = account;
  code.value = null;
  status.value = text.githubLinked(account);
}

/** Asks again after the delay GitHub gave, while this screen is shown. */
function wait(seconds: number): void {
  timer = setTimeout(async () => {
    try {
      const account = await props.client.pollGithubLink();
      if (left) return;
      if (account === null) wait(seconds);
      else linked(account);
    } catch (error) {
      failed(error);
    }
  }, seconds * 1000);
}

async function start(): Promise<void> {
  if (busy.value || code.value) return;
  busy.value = true;
  failure.value = null;
  try {
    const started = await props.client.startGithubLink(clientId.value.trim() || undefined);
    if (left) return;
    code.value = started;
    status.value = text.waitingGithub;
    wait(started.interval);
  } catch (error) {
    failed(error);
  } finally {
    busy.value = false;
  }
}

onMounted(async () => {
  try {
    const account = await props.client.githubStatus();
    if (account === null) status.value = text.githubFirst;
    else linked(account);
    login.value = account;
  } catch (error) {
    // The form stays: linking again is how a broken link is repaired.
    failed(error);
    login.value = null;
  }
});
onUnmounted(() => {
  left = true;
  clearTimeout(timer);
});
</script>

<template>
  <p>{{ text.githubAbout }}</p>
  <p role="status">{{ status }}</p>
  <p v-if="failure" role="alert" class="reason">{{ text.actionFailed(failure) }}</p>

  <dl v-if="code">
    <dt>{{ text.codeLabel }}</dt>
    <dd><code>{{ code.code }}</code> <CopyButton :value="code.code" :label="text.copyValue(code.code)" /></dd>
    <dt>{{ text.pageLabel }}</dt>
    <dd><code>{{ code.page }}</code> <CopyButton :value="code.page" :label="text.copyValue(code.page)" /></dd>
  </dl>
  <form v-else-if="login === null" class="form" @submit.prevent="start">
    <label :for="`${id}-client`">{{ text.clientId }}</label>
    <input :id="`${id}-client`" v-model="clientId" type="text" maxlength="100" autocomplete="off" spellcheck="false" />
    <p><button type="submit" class="primary" :aria-disabled="busy">{{ text.startLink }}</button></p>
  </form>
  <p v-if="login"><a class="btn primary" :href="href('new-project')">{{ text.newProject }}</a></p>
</template>
