<script setup lang="ts">
import { ref } from "vue";

import { text } from "../strings";

const props = defineProps<{ value: string }>();
/** Said aloud once, by the live region. */
const outcome = ref("");

async function copy(): Promise<void> {
  outcome.value = "";
  try {
    await navigator.clipboard.writeText(props.value);
    outcome.value = text.copied(props.value);
  } catch {
    outcome.value = text.copyFailed;
  }
}
</script>

<template>
  <button type="button" class="copy" :aria-label="text.copyUrl(value)" @click="copy">{{ text.copy }}</button>
  <span role="status" class="visually-hidden">{{ outcome }}</span>
</template>
