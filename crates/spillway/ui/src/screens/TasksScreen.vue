<script setup lang="ts">
import { computed, ref, useId } from "vue";

import type { Collected, TaskState, TrackedTask } from "../data/types";
import { href } from "../route";
import { taskState, text, waitingReason } from "../strings";

const props = defineProps<{ tasks: Collected<TrackedTask> }>();

const state = ref<TaskState | "">("");
const project = ref("");
const stateId = useId();
const projectId = useId();

const projects = computed(() => [...new Set(props.tasks.items.map((t) => t.task.project))].sort());
const shown = computed(() =>
  props.tasks.items.filter(
    ({ task }) =>
      (state.value === "" || task.state === state.value) &&
      (project.value === "" || task.project === project.value),
  ),
);
</script>

<template>
  <p><a class="btn primary" :href="href('tasks', 'new')">{{ text.newTask }}</a></p>
  <p v-if="tasks.missing.length" class="reason">{{ text.missing(tasks.missing.join(", ")) }}</p>
  <div class="filters">
    <p>
      <label :for="stateId">{{ text.filterState }}</label>
      <select :id="stateId" v-model="state">
        <option value="">{{ text.allStates }}</option>
        <option v-for="(label, value) in taskState" :key="value" :value="value">{{ label }}</option>
      </select>
    </p>
    <p>
      <label :for="projectId">{{ text.filterProject }}</label>
      <select :id="projectId" v-model="project">
        <option value="">{{ text.allProjects }}</option>
        <option v-for="name in projects" :key="name" :value="name">{{ name }}</option>
      </select>
    </p>
    <p role="status" class="detail">{{ text.taskCount(shown.length) }}</p>
  </div>
  <p v-if="shown.length === 0" class="detail">{{ text.noTask }}</p>
  <div v-else class="scroll" role="region" tabindex="0" :aria-label="text.sections.tasks">
    <table>
      <caption class="visually-hidden">{{ text.sections.tasks }}</caption>
      <thead>
        <tr><th v-for="column in text.taskColumns" :key="column" scope="col">{{ column }}</th></tr>
      </thead>
      <tbody>
        <tr v-for="{ orchestrator, task } in shown" :key="`${orchestrator}/${task.id}`">
          <th scope="row"><a :href="href('tasks', `${orchestrator}/${task.id}`)">{{ task.title }}</a></th>
          <td>{{ task.project }}</td>
          <td>
            <span class="badge">{{ taskState[task.state] }}</span>
            <span v-if="task.waiting_reason" class="detail">{{ text.waitsFor(waitingReason[task.waiting_reason]) }}</span>
          </td>
          <td>{{ task.level }}</td>
          <td>{{ task.model ?? text.noModel }}</td>
          <td><a :href="href('environments', orchestrator)">{{ orchestrator }}</a></td>
        </tr>
      </tbody>
    </table>
  </div>
</template>
