<script setup lang="ts">
import GaugeBar from "./GaugeBar.vue";

/** `bare`: the figures are already written beside it, so only the bar is drawn. */
defineProps<{ label: string; used: number; limit: number; description: string; bare?: boolean }>();
</script>

<template>
  <div class="measure" :data-bare="bare || undefined">
    <template v-if="!bare">
      <span class="measure-name">{{ label }}</span>
      <span aria-hidden="true" class="mono">{{ used }} / {{ limit }}</span>
    </template>
    <GaugeBar :used="used" :limit="limit" :description="description" />
    <slot />
  </div>
</template>
