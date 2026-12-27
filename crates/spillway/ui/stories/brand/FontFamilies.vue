<script setup lang="ts">
import { group, purpose, type Language } from "./Specimens";

defineProps<{ language: Language }>();
</script>

<template>
  <ul class="cards">
    <li v-for="token in group('font')" :key="token.path" class="card" :style="{ fontFamily: `var(${token.extension.css})` }">
      <strong>{{ (token.value as string[])[0] }}</strong>
      <span>Aa Bb Cc Éé 0123456789</span>
      <span class="detail">{{ purpose(token, language) }}</span>
    </li>
  </ul>
</template>
