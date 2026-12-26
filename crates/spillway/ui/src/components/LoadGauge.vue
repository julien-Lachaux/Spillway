<script setup lang="ts">
/** `bare`: the figures are already written beside it, so only the bar is drawn. */
defineProps<{ label: string; used: number; limit: number; description: string; bare?: boolean }>();
</script>

<template>
  <div class="measure" :data-bare="bare || undefined">
    <template v-if="!bare">
      <span class="measure-name">{{ label }}</span>
      <span aria-hidden="true" class="mono">{{ used }} / {{ limit }}</span>
    </template>
    <svg class="gauge" :data-full="used >= limit" viewBox="0 0 100 6" preserveAspectRatio="none" role="img" :aria-label="description">
      <rect class="gauge-track" width="100" height="6" />
      <rect class="gauge-fill" :width="limit > 0 ? Math.min(100, (used / limit) * 100) : 0" height="6" />
    </svg>
    <slot />
  </div>
</template>
