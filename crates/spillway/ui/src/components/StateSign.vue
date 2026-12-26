<script setup lang="ts">
// The sign of a warning or of an error, where no badge carries it. The words are always beside it.
defineProps<{ level: "warning" | "danger" }>();
</script>

<template>
  <span class="sign" :data-level="level" aria-hidden="true"></span>
</template>
