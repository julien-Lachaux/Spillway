<script setup lang="ts">
// A share of a limit, as a bar. Its description gives the figures: the bar alone says nothing.
defineProps<{ used: number; limit: number; description: string }>();
</script>

<template>
  <svg class="gauge" :data-full="used >= limit" viewBox="0 0 100 6" preserveAspectRatio="none" role="img" :aria-label="description">
    <rect class="gauge-track" width="100" height="6" />
    <rect class="gauge-fill" :width="limit > 0 ? Math.min(100, (used / limit) * 100) : 0" height="6" />
  </svg>
</template>
