<script setup lang="ts">
// Why something failed: a sentence that is announced, then the words of the core, not translated,
// for whoever looks for the cause.
import type { Explained } from "../failure";
import { text } from "../strings";

defineProps<{ failure: Explained }>();
</script>

<template>
  <span class="failure">
    <span role="alert" class="reason">{{ failure.text }}</span>
    <span v-if="failure.detail" class="detail">{{ text.technicalDetail }} <code lang="en">{{ failure.detail }}</code></span>
  </span>
</template>
