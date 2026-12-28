<script setup lang="ts">
// How the window looks: its zoom and its main colour. Both apply at once, and stay on this workstation.
import { computed, inject, useId } from "vue";

import { accents, DEFAULT, displayKey, stepped, zooms } from "../display";
import { displayText } from "../strings";
import BaseButton from "./BaseButton.vue";
import BaseCard from "./BaseCard.vue";
import ColourSwatches from "./ColourSwatches.vue";
import GaugeBar from "./GaugeBar.vue";
import StatePill from "./StatePill.vue";

const { zoom, said, setZoom, accent, setAccent } = inject(displayKey)!;
const id = useId();
const colours = accents.map((value) => ({ value, label: displayText.colours[value] }));
const chosen = computed({ get: () => accent.value, set: setAccent });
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

  <BaseCard :aria-labelledby="`${id}-colour`">
    <h3 :id="`${id}-colour`">{{ displayText.colour }}</h3>
    <ColourSwatches v-model="chosen" :options="colours" :aria-labelledby="`${id}-colour`" :aria-describedby="`${id}-states`" />
    <div class="preview" role="group" :aria-label="displayText.preview">
      <GaugeBar :used="62" :limit="100" :description="displayText.gauge" />
      <StatePill severity="ok">{{ displayText.states.ok }}</StatePill>
      <StatePill severity="warning">{{ displayText.states.warning }}</StatePill>
      <StatePill severity="danger">{{ displayText.states.danger }}</StatePill>
      <StatePill state="starting">{{ displayText.states.info }}</StatePill>
    </div>
    <p :id="`${id}-states`" class="detail" aria-live="polite">{{ displayText.shifts[accent] ?? displayText.unchanged }}</p>
  </BaseCard>
</template>

<style scoped>
.card {
  max-width: 640px;
}

.card + .card {
  margin-top: 12px;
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

.preview {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px 18px;
  margin-top: 14px;
}

.preview .gauge {
  width: 120px;
}
</style>
