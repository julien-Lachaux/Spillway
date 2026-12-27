<script setup lang="ts">
// A shape per state, so that nothing rests on the colour. The words are always beside it.
import { computed } from "vue";

import { severityOf, type ShownState } from "../rulesets";
import StateSign from "./StateSign.vue";

const props = defineProps<{ state: ShownState }>();
const severity = computed(() => severityOf[props.state]);
</script>

<template>
  <StateSign v-if="severity === 'danger' || severity === 'warning'" :level="severity" class="ruleset-icon" />
  <svg v-else class="ruleset-icon" :data-severity="severity" viewBox="0 0 24 24" aria-hidden="true">
    <circle cx="12" cy="12" r="9" />
    <path v-if="state === 'extra'" d="M8 12h8" />
    <path v-else-if="state !== 'ok'" d="M9.8 9.5a2.3 2.3 0 113.2 2.3c-.7.4-1 .8-1 1.7M12 16.6v.1" />
  </svg>
</template>
