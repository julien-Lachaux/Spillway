<script setup lang="ts">
import { ref } from "vue";

import type { DataClient } from "../data/client";
import type { KeyState, Repository } from "../data/types";
import ErrorHelp from "../documentation/ErrorHelp.vue";
import { keyState, text } from "../strings";

// The state of a deploy key is asked on demand: the check reaches GitHub from the environment.
const props = defineProps<{ client: DataClient; environment: string; repository: Repository }>();

const busy = ref(false);
const found = ref<KeyState | null>(null);
const failure = ref<string | null>(null);

async function check(): Promise<void> {
  if (busy.value) return;
  busy.value = true;
  found.value = null;
  failure.value = null;
  try {
    found.value = await props.client.checkKey(props.environment, props.repository.project);
  } catch (error) {
    failure.value = error instanceof Error ? error.message : String(error);
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <span v-if="repository.key.fingerprint === null" class="detail">{{ text.keyAbsent }}</span>
  <span v-else class="action">
    <button type="button" class="ghost" :aria-label="text.checkKeyName(repository.project, environment)" :aria-disabled="busy" @click="check">{{ text.checkKey }}</button>
    <span role="status" class="detail">
      <template v-if="busy">{{ text.keyChecking }}</template>
      <template v-else-if="found">{{ keyState[found] }}</template>
    </span>
    <span v-if="found === 'revoked'" class="reason">{{ text.rotateKey(repository.remote.replace("github/", ""), environment) }}</span>
    <span v-if="failure" role="alert" class="reason">{{ text.actionFailed(failure) }} <ErrorHelp :error="failure" /></span>
  </span>
</template>
