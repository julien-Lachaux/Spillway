<script setup lang="ts">
import type { ShadowLayer } from "../../design-system/tokens";
import { group, nameOf, purpose, type FlatShadow, type Language } from "./Specimens";

defineProps<{ language: Language }>();

/** The value of the token itself: some have no name in CSS, where `--glow` gives the colour. */
function drawn(token: FlatShadow): Record<string, string> {
  const layers = [token.value].flat().map(({ color, offsetX, offsetY, blur, spread }: ShadowLayer) => {
    const share = Math.round((color.alpha ?? 1) * 255).toString(16).padStart(2, "0");
    const lengths = [offsetX, offsetY, blur, ...(token.extension.filter ? [] : [spread])];
    return `${lengths.map(({ value }) => `${value}px`).join(" ")} ${color.hex}${share}`;
  });
  return token.extension.filter
    ? { filter: layers.map((layer) => `drop-shadow(${layer})`).join(" ") }
    : { boxShadow: layers.join(", ") };
}
</script>

<template>
  <ul>
    <li v-for="token in group('shadow') as FlatShadow[]" :key="token.path">
      <svg v-if="token.extension.filter" class="icon" viewBox="0 0 24 24" aria-hidden="true" :style="drawn(token)"><path d="M5 5l14 14M19 5L5 19" /></svg>
      <span v-else class="box" :style="drawn(token)"></span>
      <code>{{ nameOf(token) }}</code>
      <span class="detail">{{ purpose(token, language) }}</span>
    </li>
  </ul>
</template>

<style scoped>
ul {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(200px, 1fr));
  gap: 14px;
  margin: 0;
  padding: 0;
  list-style: none;
}

li {
  display: grid;
  justify-items: center;
  align-content: start;
  gap: 10px;
  padding: 28px 14px 14px;
  text-align: center;
}

.icon,
.box {
  height: 40px;
  margin-bottom: 14px;
}

.icon {
  width: 40px;
  color: var(--color-neon);
}

.box {
  width: 120px;
  border-radius: var(--radius-md);
  background: var(--color-surface);
}
</style>
