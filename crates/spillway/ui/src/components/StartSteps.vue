<script setup lang="ts">
// The steps of a `workspace.up`, as the environment says them.
import { computed, ref, useId, watch } from "vue";

import type { StartStep, Workspace } from "../data/types";
import { startText } from "../strings";
import BaseCard from "./BaseCard.vue";
import StateSign from "./StateSign.vue";

const props = defineProps<{
  workspace: Workspace;
  /**
   * `false`: the project declares no `workspace.up`. A step past the worktree still shows the three:
   * an isolated project starts the containers it declares instead.
   */
  hasUp: boolean;
}>();

const id = useId();
const steps = computed<StartStep[]>(() => {
  const past = props.workspace.step === "containers" || props.workspace.step === "route";
  return props.hasUp || past ? ["worktree", "containers", "route"] : ["worktree"];
});
/** `-1`: not said, or a step this view does not know. */
const at = computed(() => (props.workspace.step ? steps.value.indexOf(props.workspace.step) : -1));
const starting = computed(() => props.workspace.state === "starting");
const failed = computed(() => props.workspace.state === "failed");
const shown = computed(() => starting.value || (failed.value && at.value >= 0));

function stateOf(index: number): keyof typeof startText.state {
  if (index < at.value) return "done";
  if (index > at.value) return "pending";
  return failed.value ? "failed" : "current";
}

/** What changed since the screen was shown, said without moving the focus. */
const announcement = ref("");
watch(
  () => [props.workspace.state, at.value] as const,
  ([state, index], [before]) => {
    const step = steps.value[index];
    if (state === "starting" && step) {
      announcement.value = startText.announce(startText.steps[step], index + 1, steps.value.length);
    } else if (before !== "starting") {
      announcement.value = "";
    } else if (state === "running") {
      announcement.value = startText.ready;
    } else if (state === "failed") {
      announcement.value = step ? startText.failedAt(startText.steps[step]) : startText.failed;
    }
  },
);
</script>

<template>
  <!-- Always there: a live region added with its text is not announced. -->
  <p class="visually-hidden" role="status">{{ announcement }}</p>
  <BaseCard v-if="shown" :aria-labelledby="id">
    <h2 :id="id">{{ starting ? startText.title : startText.failedTitle }}</h2>
    <p v-if="at < 0" class="detail">{{ startText.unknownStep }}</p>
    <ol v-else class="stepper" :aria-labelledby="id">
      <li v-for="(step, index) in steps" :key="step" :data-state="stateOf(index)" :aria-current="starting && index === at ? 'step' : undefined">
        <span class="number" aria-hidden="true">
          <StateSign v-if="stateOf(index) === 'failed'" level="danger" />
          <template v-else>{{ stateOf(index) === "done" ? "✓" : index + 1 }}</template>
        </span>
        <span>{{ startText.steps[step] }}</span>
        <span class="state" :class="{ reason: stateOf(index) === 'failed' }">{{ startText.state[stateOf(index)] }}</span>
      </li>
    </ol>
  </BaseCard>
</template>
