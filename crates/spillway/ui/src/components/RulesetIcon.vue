<script setup lang="ts">
// A shape per state, so that nothing rests on the colour. The words are always beside it.
import { severityOf, type ShownState } from "../rulesets";

defineProps<{ state: ShownState }>();
</script>

<template>
  <svg class="ruleset-icon" :data-severity="severityOf[state]" viewBox="0 0 24 24" aria-hidden="true">
    <template v-if="severityOf[state] === 'danger' || severityOf[state] === 'warning'">
      <path d="M12 3.5L2.5 20h19z" />
      <path class="inside" d="M12 10v4.5M12 17.2v.1" />
    </template>
    <template v-else>
      <circle cx="12" cy="12" r="9" />
      <path v-if="state === 'ok'" d="M8 12.3l2.7 2.7L16 9.5" />
      <path v-else-if="state === 'extra'" d="M8 12h8" />
      <path v-else d="M9.8 9.5a2.3 2.3 0 113.2 2.3c-.7.4-1 .8-1 1.7M12 16.6v.1" />
    </template>
  </svg>
</template>
