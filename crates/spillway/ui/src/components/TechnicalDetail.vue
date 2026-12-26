<script setup lang="ts">
// The words of the core, for whoever looks for the cause: not translated, and marked as English
// so that a screen reader pronounces them as such.
import { text } from "../strings";

defineProps<{ words: string }>();
</script>

<template>
  <span class="detail">{{ text.technicalDetail }} <code lang="en">{{ words }}</code></span>
</template>
