<script setup lang="ts">
defineProps<{ label: string; used: number; limit: number; description: string }>();
</script>

<template>
  <div class="measure">
    <span class="measure-name">{{ label }}</span>
    <span aria-hidden="true" class="mono">{{ used }} / {{ limit }}</span>
    <svg class="gauge" :data-full="used >= limit" viewBox="0 0 100 6" preserveAspectRatio="none" role="img" :aria-label="description">
      <rect class="gauge-track" width="100" height="6" />
      <rect class="gauge-fill" :width="limit > 0 ? Math.min(100, (used / limit) * 100) : 0" height="6" />
    </svg>
    <slot />
  </div>
</template>
