<script setup lang="ts">
// How the window looks. It applies at once, and stays on this workstation.
import { inject, useId } from "vue";

import { DEFAULT, displayKey, stepped, zooms } from "../display";
import { displayText } from "../strings";
import BaseButton from "./BaseButton.vue";
import BaseCard from "./BaseCard.vue";

const { zoom, said, setZoom } = inject(displayKey)!;
const id = useId();
</script>

<template>
  <BaseCard :aria-labelledby="`${id}-zoom`">
    <h3 :id="`${id}-zoom`">{{ displayText.zoom }}</h3>
    <div class="line">
      <div class="steps" role="group" :aria-labelledby="`${id}-zoom`">
        <BaseButton :name="displayText.out" :aria-describedby="`${id}-now`" :unavailable="zoom === zooms[0]" @click="setZoom(stepped(zoom, -1))">−</BaseButton>
        <!-- Changed by the wheel or the keys, the note over the screen says it. -->
        <output :id="`${id}-now`" :aria-live="said ? 'off' : 'polite'">{{ displayText.percent(zoom) }}</output>
        <BaseButton :name="displayText.in" :aria-describedby="`${id}-now`" :unavailable="zoom === zooms.at(-1)" @click="setZoom(stepped(zoom, 1))">+</BaseButton>
      </div>
      <BaseButton look="ghost" :aria-describedby="`${id}-now`" :unavailable="zoom === DEFAULT" @click="setZoom(DEFAULT)">{{ displayText.reset }}</BaseButton>
    </div>
    <p class="detail">
      <kbd>Ctrl</kbd> + {{ displayText.wheel }}, <kbd>Ctrl +</kbd> {{ displayText.and }} <kbd>Ctrl −</kbd>
      {{ displayText.anywhere }} <kbd>Ctrl 0</kbd> {{ displayText.back }}
    </p>
  </BaseCard>
</template>

<style scoped>
.card {
  max-width: 640px;
}

/* Over the space that the screen gives a heading. */
section.card h3 {
  margin: 0 0 10px;
}

.line {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 12px;
}

.steps {
  display: flex;
  align-items: center;
  gap: 6px;
}

.steps button {
  width: 32px;
  padding: 0;
  font-size: 16px;
  line-height: 1;
}

.steps output {
  min-width: 56px;
  text-align: center;
  font: var(--type-strong);
  font-variant-numeric: tabular-nums;
}
</style>
