<script setup lang="ts">
import { ref } from "vue";

import BaseButton from "./BaseButton.vue";
import FailureNote from "./FailureNote.vue";
import { explain, type Explained } from "../failure";
import type { DataClient } from "../data/client";
import type { Route } from "../data/types";
import { text } from "../strings";

const props = defineProps<{ client: DataClient; environment: string; host: string }>();

const busy = ref(false);
const found = ref<Route | null>(null);
const failure = ref<Explained | null>(null);

async function probe(): Promise<void> {
  if (busy.value) return;
  busy.value = true;
  found.value = null;
  failure.value = null;
  try {
    found.value = await props.client.probeRoute(props.environment, props.host);
  } catch (error) {
    failure.value = explain(error);
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <span class="action">
    <BaseButton look="ghost" :name="text.probeName(host)" :unavailable="busy" @click="probe">{{ text.probe }}</BaseButton>
    <span role="status" class="detail">
      <template v-if="busy">{{ text.probing }}</template>
      <template v-else-if="found">{{ found.responds ? text.responds(found.status) : text.silentUrl(found.status) }}</template>
    </span>
    <FailureNote v-if="failure" :failure="failure" />
  </span>
</template>
