<script setup lang="ts">
// In the place of a list with nothing to show: what is missing, what it is for, and the first step.
defineProps<{
  title: string;
  /** The level of the title in the page. */
  level?: 2 | 3;
}>();
defineSlots<{
  /** One sentence. */
  default(): unknown;
  /** One main action, and a discreet one at most. */
  actions?(): unknown;
}>();
</script>

<template>
  <div class="empty">
    <component :is="`h${level ?? 2}`">{{ title }}</component>
    <p><slot /></p>
    <div v-if="$slots.actions" class="actions"><slot name="actions" /></div>
  </div>
</template>
