<script setup lang="ts">
import { computed, ref } from "vue";

import BaseButton from "./BaseButton.vue";
import FailureNote from "./FailureNote.vue";
import { explain, type Explained } from "../failure";
import type { DataClient } from "../data/client";
import type { KeyState, Repository } from "../data/types";
import { keyState, text } from "../strings";

// The state of a deploy key is asked on demand: the check reaches GitHub from the environment.
const props = defineProps<{ client: DataClient; environment: string; repository: Repository; /** What another check found. */ known?: KeyState | null }>();

const busy = ref(false);
const checked = ref<KeyState | null>(null);
const found = computed(() => checked.value ?? props.known ?? null);
const failure = ref<Explained | null>(null);

async function check(): Promise<void> {
  if (busy.value) return;
  busy.value = true;
  checked.value = null;
  failure.value = null;
  try {
    checked.value = await props.client.checkKey(props.environment, props.repository.project);
  } catch (error) {
    failure.value = explain(error);
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <span v-if="repository.key.fingerprint === null" class="detail">{{ text.keyAbsent }}</span>
  <span v-else class="action">
    <BaseButton look="ghost" :name="text.checkKeyName(repository.project, environment)" :unavailable="busy" @click="check">{{ text.checkKey }}</BaseButton>
    <span role="status" class="detail">
      <template v-if="busy">{{ text.keyChecking }}</template>
      <template v-else-if="found">{{ keyState[found] }}</template>
    </span>
    <span v-if="found === 'revoked'" class="reason">{{ text.rotateKey(repository.remote.replace("github/", ""), environment) }}</span>
    <FailureNote v-if="failure" :failure="failure" />
  </span>
</template>
