<script setup lang="ts">
import { computed, ref, useId } from "vue";

import type { DataClient } from "../data/client";
import { text } from "../strings";
import ActionButton from "./ActionButton.vue";
import SelectBox from "./SelectBox.vue";

const props = defineProps<{
  client: DataClient;
  project: string;
  from: string;
  /** The other orchestrators that run. */
  targets: string[];
}>();

const chosen = ref("");
const to = computed(() => (props.targets.includes(chosen.value) ? chosen.value : props.targets[0]!));
const id = useId();
</script>

<template>
  <div class="move">
    <label :for="id">{{ text.moveTo(project) }}</label>
    <SelectBox
      :id="id"
      :model-value="to"
      :options="targets.map((name) => ({ value: name, label: name }))"
      @update:model-value="chosen = $event"
    />
    <ActionButton
      :label="text.move(project)"
      :done="text.moved(project, to)"
      :confirm="{ title: text.moveTitle(project, to), detail: text.moveDetail }"
      :action="() => client.moveProject(project, from, to)"
    />
  </div>
</template>
