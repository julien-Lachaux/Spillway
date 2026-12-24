<script setup lang="ts">
import { computed, ref, useId } from "vue";

import type { DataClient } from "../data/client";
import { text } from "../strings";
import ActionButton from "./ActionButton.vue";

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
    <select :id="id" :value="to" @change="chosen = ($event.target as HTMLSelectElement).value">
      <option v-for="name in targets" :key="name" :value="name">{{ name }}</option>
    </select>
    <ActionButton
      :label="text.move(project)"
      :done="text.moved(project, to)"
      :confirm="{ title: text.moveTitle(project, to), detail: text.moveDetail }"
      :action="() => client.moveProject(project, from, to)"
    />
  </div>
</template>
