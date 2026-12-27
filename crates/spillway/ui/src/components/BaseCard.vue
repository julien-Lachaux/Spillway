<script setup lang="ts">
// Groups what goes together. As a section it is named by its title: `aria-labelledby`.
withDefaults(defineProps<{ as?: "section" | "div" | "ul" | "li" | "p" }>(), { as: "section" });
</script>

<template>
  <component :is="as" class="card"><slot /></component>
</template>
