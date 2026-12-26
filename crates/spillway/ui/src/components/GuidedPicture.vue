<script setup lang="ts">
// A sketch of the page to act on. Inside: `i` for what does not matter (its width as a style),
// `.f` for a field, `.hot` for what to click. Hidden from screen readers: the step says it in words.
defineProps<{ address: string; caption: string }>();
</script>

<template>
  <figure class="guided-picture" aria-hidden="true">
    <div class="address">{{ address }}</div>
    <div class="page"><slot /></div>
    <figcaption>{{ caption }}</figcaption>
  </figure>
</template>
