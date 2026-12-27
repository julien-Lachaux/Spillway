<script setup lang="ts">
import type { TextStyle } from "../../design-system/tokens";
import { group, nameOf, purpose, type Language } from "./Specimens";

const props = defineProps<{ language: Language }>();

const samples: Record<string, { fr: string; en: string }> = {
  display: { fr: "Bienvenue dans Spillway", en: "Welcome to Spillway" },
  mono: { fr: "spillway-env workspace up", en: "spillway-env workspace up" },
  kpi: { fr: "1 204", en: "1,204" },
};
const sample = (name: string) =>
  (samples[name] ?? {
    fr: "Un environnement est une machine qui porte des projets.",
    en: "An environment is a machine that hosts projects.",
  })[props.language];
const measure = (value: unknown) => {
  const { fontSize, fontWeight, lineHeight } = value as TextStyle;
  return `${fontWeight} · ${fontSize.value} px · ${lineHeight}`;
};
</script>

<template>
  <dl>
    <div v-for="token in group('type')" :key="token.path">
      <dt><code>{{ nameOf(token) }}</code> <span class="detail">{{ measure(token.value) }}</span></dt>
      <dd>
        <p :style="{ font: `var(${token.extension.css})` }">{{ sample(nameOf(token)) }}</p>
        <span class="detail">{{ purpose(token, language) }}</span>
      </dd>
    </div>
  </dl>
</template>

<style scoped>
dl {
  margin: 0;
}

dl > div {
  padding: 12px 0;
  border-bottom: 1px solid var(--color-divider);
}

dd {
  margin: 0;
}
</style>
