<script setup lang="ts">
import { ref } from "vue";

import { text } from "../strings";
import BaseButton from "./BaseButton.vue";

/** `label`: the accessible name, for what is not a URL. `words`: what the button says, with room for it. */
const props = defineProps<{ value: string; label?: string; words?: string }>();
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
  <BaseButton look="ghost" class="copy" :name="label ?? (words ? `${words} ${value}` : text.copyUrl(value))" @click="copy">{{ words ?? text.copy }}</BaseButton>
  <span role="status" class="visually-hidden">{{ outcome }}</span>
</template>
