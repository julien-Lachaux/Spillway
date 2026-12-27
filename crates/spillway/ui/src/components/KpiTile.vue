<script setup lang="ts">
// A figure of the overview, in a list of class `tiles`. With an address, the whole tile leads there.
defineProps<{ label: string; href?: string }>();
</script>

<template>
  <li class="tile">
    <a v-if="href" class="detail" :href="href">{{ label }}</a>
    <span v-else class="detail">{{ label }}</span>
    <span class="tile-value"><slot name="figure" /></span>
    <slot />
  </li>
</template>
