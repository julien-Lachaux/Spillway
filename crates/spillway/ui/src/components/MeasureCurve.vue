<script setup lang="ts">
import { computed } from "vue";

import { text } from "../strings";

const props = defineProps<{
  measure: string;
  environment: string;
  /** Current value, in percent. */
  value: number;
  limit: number;
  /** Past values in percent, `time` in seconds; a missing step is a gap. */
  points: { time: number; percent: number }[];
  step: number;
  /** For a detail screen: the value large, the curve wide, what it is made of below. */
  large?: boolean;
  detail?: string;
}>();

const width = 120;
const height = 28;
const y = (percent: number) => height - 2 - (Math.min(100, Math.max(0, percent)) / 100) * (height - 4);

/** One line per stretch without a gap. */
const lines = computed(() => {
  const first = props.points[0]?.time ?? 0;
  const span = (props.points.at(-1)?.time ?? first) - first || 1;
  const stretches: string[][] = [];
  let previous = Number.NEGATIVE_INFINITY;
  for (const point of props.points) {
    if (point.time - previous > props.step * 1.5) stretches.push([]);
    previous = point.time;
    const x = 2 + ((point.time - first) / span) * (width - 4);
    stretches.at(-1)!.push(`${x.toFixed(1)},${y(point.percent).toFixed(1)}`);
  }
  return stretches.map((s) => s.join(" "));
});

const summary = computed(() => {
  const all = [...props.points.map((p) => p.percent), props.value];
  return text.curve(props.measure, props.environment, Math.min(...all), Math.max(...all), props.value);
});
</script>

<template>
  <div class="measure" :data-large="large ? '' : undefined">
    <span class="measure-name">{{ measure }}</span>
    <span v-if="large" class="value-line">
      <span class="mono">{{ value }} %</span>
      <span v-if="value >= limit" class="alert" :data-saturated="value >= 100">
        <span aria-hidden="true">▲</span> {{ value >= 100 ? text.saturated : text.above(limit) }}
      </span>
    </span>
    <svg v-if="points.length > 1" class="curve" :viewBox="`0 0 ${width} ${height}`" :width="width" :height="height" :preserveAspectRatio="large ? 'none' : undefined" role="img" :aria-label="summary">
      <line class="curve-threshold" x1="0" :x2="width" :y1="y(limit)" :y2="y(limit)" />
      <polyline v-for="(line, index) in lines" :key="index" class="curve-line" :points="line" />
    </svg>
    <template v-if="!large">
      <span class="mono">{{ value }} %</span>
      <span v-if="value >= limit" class="alert" :data-saturated="value >= 100">
        <span aria-hidden="true">▲</span> {{ value >= 100 ? text.saturated : text.above(limit) }}
      </span>
    </template>
    <span v-if="large && detail" class="detail">{{ detail }}</span>
  </div>
</template>
