<script setup lang="ts">
import type { Language } from "./Specimens";

defineProps<{ language: Language }>();

// The final files of the brand, as they are: a logo is never drawn again.
const files = {
  ...import.meta.glob<string>("../../src/assets/{logotype,symbol,favicon}*.svg", { eager: true, query: "?url", import: "default" }),
  ...import.meta.glob<string>("../../design-system/logos/*.svg", { eager: true, query: "?url", import: "default" }),
};
const urls = new Map(Object.entries(files).map(([path, url]) => [path.split("/").at(-1)!.replace(".svg", ""), url]));

const families = [
  { fr: "Logotype, sans fond", en: "Logotype, without a ground", names: ["logotype-on-dark", "logotype-on-light", "logotype-mono-white", "logotype-mono-black"] },
  { fr: "Logotype, avec son fond", en: "Logotype, with its ground", names: ["logotype-dark-ground", "logotype-light-ground"] },
  { fr: "Symbole, à partir de 32 px", en: "Symbol, from 32 px", names: ["symbol-on-dark", "symbol-on-light"] },
  { fr: "Symbole simplifié, de 16 à 31 px", en: "Simplified symbol, from 16 to 31 px", names: ["symbol-small-on-dark", "symbol-small-on-light"] },
  { fr: "Icône de l’application", en: "Icon of the application", names: ["icon-square-dark", "icon-square-light", "icon-square-pink", "icon-round-dark", "icon-round-light", "icon-round-pink"] },
  { fr: "Icône simplifiée, de 16 à 31 px", en: "Simplified icon, from 16 to 31 px", names: ["favicon", "icon-square-light-small", "icon-square-pink-small", "icon-round-dark-small", "icon-round-light-small", "icon-round-pink-small"] },
];
const small = (name: string) => /small|favicon/.test(name);
</script>

<template>
  <section v-for="family in families" :key="family.en">
    <h3>{{ family[language] }}</h3>
    <ul>
      <li v-for="name in family.names" :key="name">
        <span class="ground" :class="{ light: /on-light|black/.test(name) }"><img :src="urls.get(name)" :alt="`Spillway, ${name}`" :height="small(name) ? 24 : 64" /></span>
        <code>{{ name }}.svg</code>
      </li>
    </ul>
  </section>
</template>

<style scoped>
ul {
  display: flex;
  flex-wrap: wrap;
  gap: 14px;
  margin: 8px 0 24px;
  padding: 0;
  list-style: none;
}

li {
  display: grid;
  gap: 6px;
}

.ground {
  display: grid;
  place-items: center;
  min-width: 96px;
  min-height: 64px;
  padding: 16px;
  border: 1px solid var(--color-divider);
  border-radius: var(--radius-lg);
}

.light {
  background: var(--color-paper);
}
</style>
