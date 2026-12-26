<script setup lang="ts">
import { ref } from "vue";

import type { DataClient } from "../data/client";
import type { Route } from "../data/types";
import { text } from "../strings";

const props = defineProps<{ client: DataClient; environment: string; host: string }>();

const busy = ref(false);
const found = ref<Route | null>(null);
const failure = ref<string | null>(null);

async function probe(): Promise<void> {
  if (busy.value) return;
  busy.value = true;
  found.value = null;
  failure.value = null;
  try {
    found.value = await props.client.probeRoute(props.environment, props.host);
  } catch (error) {
    failure.value = error instanceof Error ? error.message : String(error);
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <span class="action">
    <button type="button" class="ghost" :aria-label="text.probeName(host)" :aria-disabled="busy" @click="probe">{{ text.probe }}</button>
    <span role="status" class="detail">
      <template v-if="busy">{{ text.probing }}</template>
      <template v-else-if="found">{{ found.responds ? text.responds(found.status) : text.silentUrl(found.status) }}</template>
    </span>
    <span v-if="failure" role="alert" class="reason">{{ text.actionFailed(failure) }}</span>
  </span>
</template>
