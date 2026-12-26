<script setup lang="ts">
// What a screen adds to the header of the page, whose title App.vue holds: a state beside it, a
// line under it, and its actions at the right.
defineProps<{ subtitle?: string }>();
defineSlots<{ state?(): unknown; subtitle?(): unknown; actions?(): unknown }>();
</script>

<template>
  <Teleport v-if="$slots.state" defer to="#page-state"><slot name="state" /></Teleport>
  <Teleport v-if="$slots.subtitle || subtitle" defer to="#page-subtitle">
    <p><slot name="subtitle">{{ subtitle }}</slot></p>
  </Teleport>
  <Teleport v-if="$slots.actions" defer to="#page-actions"><slot name="actions" /></Teleport>
</template>
