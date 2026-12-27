<script setup lang="ts">
import type { Dimension } from "../../design-system/tokens";
import { group, nameOf, purpose, type Language } from "./Specimens";

defineProps<{ language: Language; of: "space" | "size" | "radius" }>();
</script>

<template>
  <ul>
    <li v-for="token in group(of)" :key="token.path">
      <span class="drawn"><span :class="of" :style="{ '--of': `var(${token.extension.css})` }"></span></span>
      <span><code>{{ nameOf(token) }}</code> <span class="mono">{{ (token.value as Dimension).value }} px</span></span>
      <span class="detail">{{ purpose(token, language) }}</span>
    </li>
  </ul>
</template>

<style scoped>
ul {
  margin: 0;
  padding: 0;
  list-style: none;
}

li {
  display: grid;
  grid-template-columns: 240px 170px 1fr;
  align-items: center;
  gap: 14px;
  padding: 8px 0;
  border-bottom: 1px solid var(--color-divider);
}

code {
  margin-right: 8px;
}

.drawn > * {
  display: block;
  background: var(--color-accent-bg);
  border: 1px solid var(--color-brand);
}

.space,
.size {
  box-sizing: border-box;
  width: var(--of);
  height: 14px;
}

.radius {
  width: 72px;
  height: 40px;
  border-radius: var(--of);
}
</style>
