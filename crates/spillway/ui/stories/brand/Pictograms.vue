<script setup lang="ts">
import SectionIcon from "../../src/components/SectionIcon.vue";
import { screens, type Screen } from "../../src/route";

const names: (Screen | "search")[] = [...screens, "search"];
</script>

<template>
  <ul>
    <li v-for="name in names" :key="name"><SectionIcon :screen="name" /><code>{{ name }}</code></li>
  </ul>
</template>

<style scoped>
ul {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(120px, 1fr));
  gap: 14px;
  margin: 0;
  padding: 0;
  list-style: none;
}

li {
  display: grid;
  justify-items: center;
  gap: 8px;
}

li .icon {
  width: 24px;
  height: 24px;
}
</style>
