<script setup lang="ts">
import { computed, inject, ref } from "vue";

import type { DataClient } from "../data/client";
import type { EnvironmentSnapshot } from "../data/types";
import { useLoad } from "../load";
import {
  environmentName,
  memoryPercent,
  ownThresholdsKey,
  type OwnThresholds,
  thresholds,
  thresholdsKey,
} from "../model";
import { detailText, text } from "../strings";
import MeasureCurve from "./MeasureCurve.vue";

/** CPU and memory of a reachable environment: last sample and the last 30 minutes. */
const props = defineProps<{
  client: DataClient;
  environment: EnvironmentSnapshot;
  /** The detailed form of a detail screen. */
  large?: boolean;
}>();

const step = 60;
const global = inject(thresholdsKey, ref(thresholds));
const own = inject(ownThresholdsKey, ref<OwnThresholds>({}));
const limits = computed(() => ({
  ...global.value,
  ...(props.environment.name === null ? {} : own.value[props.environment.name]),
}));
const current = computed(() => (props.environment.status === "ok" ? props.environment.stats : null));
const history = useLoad(async () => {
  const stats = current.value;
  if (!stats || props.environment.name === null) return null;
  const from = new Date(Date.parse(stats.sampled_at) - 30 * 60_000).toISOString();
  return props.client.history(props.environment.name, from, stats.sampled_at, step);
});

const measures = computed(() => {
  const stats = current.value;
  if (!stats) return [];
  const points = history.value?.points ?? [];
  const gb = (bytes: number) => Math.round(bytes / 1024 ** 3);
  const ownValues = props.environment.name === null ? undefined : own.value[props.environment.name];
  const detail = (made: string, key: "cpu" | "memory") =>
    `${made} · ${detailText.thresholdOf(limits.value[key], ownValues?.[key] !== undefined)}`;
  const seconds = (time: string) => Date.parse(time) / 1000;
  return [
    {
      measure: text.measure.cpu,
      detail: detail(detailText.cores(stats.cpus), "cpu"),
      value: Math.round(stats.cpu_percent),
      limit: limits.value.cpu,
      points: points.map((p) => ({ time: seconds(p.time), percent: Math.round(p.cpu_percent_mean) })),
    },
    {
      measure: text.measure.memory,
      detail: detail(detailText.gigabytes(gb(stats.mem_used_bytes), gb(stats.mem_total_bytes)), "memory"),
      value: memoryPercent(stats.mem_used_bytes, stats.mem_total_bytes),
      limit: limits.value.memory,
      points: points.map((p) => ({
        time: seconds(p.time),
        percent: memoryPercent(p.mem_used_bytes_mean, stats.mem_total_bytes),
      })),
    },
  ];
});
</script>

<template>
  <MeasureCurve
    v-for="measure in measures"
    :key="measure.measure"
    v-bind="measure"
    :large="large"
    :step="step"
    :environment="environmentName(environment)"
  />
  <p v-if="measures.length === 0" class="detail">{{ text.noMeasure }}</p>
</template>
