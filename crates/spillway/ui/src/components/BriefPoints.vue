<script setup lang="ts">
// The points a definition leaves open, all on one page: each has an answer, or waits.
import { nextTick, ref, useId } from "vue";

import type { BriefDecision, BriefPoint, BriefReading } from "../data/types";
import { briefText as say, pointText } from "../strings";

const props = defineProps<{ points: BriefPoint[]; refused: BriefReading["refused"] }>();
const decisions = defineModel<Record<string, BriefDecision>>({ required: true });

const id = useId();
/** Set once the operator wants to go on: what is missing is not said before. */
const asked = ref(false);

const of = (key: string): BriefDecision => decisions.value[key] ?? { value: "", later: false };
function set(key: string, change: Partial<BriefDecision>): void {
  decisions.value = { ...decisions.value, [key]: { ...of(key), ...change } };
}
function errorOf({ key }: BriefPoint): string {
  if (!asked.value || of(key).later) return "";
  if (!of(key).value.trim()) return say.noAnswer;
  const refused = props.refused.find((r) => r.key === key);
  return refused ? say.refused[refused.why] : "";
}

/** Whether every point is settled or set aside. Else the first that is not takes the focus. */
async function check(): Promise<boolean> {
  asked.value = true;
  // The refusals of the last reading are given by the parent.
  await nextTick();
  const first = props.points.findIndex((p) => errorOf(p) !== "");
  if (first < 0) return true;
  await nextTick();
  document.getElementById(`${id}-${first}`)?.focus();
  return false;
}
defineExpose({ check });
</script>

<template>
  <fieldset v-for="(point, index) in points" :key="point.key" class="brief-point">
    <legend>{{ pointText(point).label }}</legend>
    <p :id="`${id}-${index}-why`" class="detail">{{ pointText(point).why }}</p>
    <label class="visually-hidden" :for="`${id}-${index}`">{{ say.yourAnswer }}</label>
    <input
      :id="`${id}-${index}`"
      type="text"
      autocomplete="off"
      spellcheck="false"
      maxlength="1000"
      :value="of(point.key).value"
      :placeholder="pointText(point).example"
      :disabled="of(point.key).later"
      :aria-invalid="errorOf(point) !== ''"
      :aria-describedby="errorOf(point) ? `${id}-${index}-error ${id}-${index}-why` : `${id}-${index}-why`"
      @input="set(point.key, { value: ($event.target as HTMLInputElement).value })"
    />
    <p v-if="errorOf(point)" :id="`${id}-${index}-error`" class="reason">{{ errorOf(point) }}</p>
    <label class="check">
      <input type="checkbox" :checked="of(point.key).later" @change="set(point.key, { later: ($event.target as HTMLInputElement).checked })" />
      {{ say.later }}
    </label>
  </fieldset>
</template>
