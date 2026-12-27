<script setup lang="ts" generic="T extends string">
// One list, narrowed or whole: buttons that look like tabs, for a choice that changes no view.
import BaseButton from "./BaseButton.vue";

defineProps<{ /** What is narrowed. */ label: string; options: readonly { value: T; label: string }[] }>();
const chosen = defineModel<T>({ required: true });
</script>

<template>
  <div class="tabs switches" role="group" :aria-label="label">
    <BaseButton v-for="one in options" :key="one.value" :aria-pressed="chosen === one.value" @click="chosen = one.value">{{ one.label }}</BaseButton>
  </div>
</template>
