<script setup lang="ts">
import BaseButton from "../components/BaseButton.vue";
import PageHeader from "../components/PageHeader.vue";
import { computed, ref, useId } from "vue";

import SelectBox from "../components/SelectBox.vue";
import StatePill from "../components/StatePill.vue";
import TaskLinks from "../components/TaskLinks.vue";
import type { Collected, EnvironmentSnapshot, TaskState, TrackedTask } from "../data/types";
import { executionEnvironment, phaseOf } from "../model";
import { href } from "../route";
import { taskBadge } from "../publication";
import { taskState, text, waitingReason } from "../strings";

const props = defineProps<{
  tasks: Collected<TrackedTask>;
  environments: EnvironmentSnapshot[];
  /** Inside the orchestrator, whose header has the action. */
  embedded?: boolean;
}>();

const state = ref<TaskState | "">("");
const project = ref("");
const states: { value: TaskState | ""; label: string }[] = [
  { value: "", label: text.allStates },
  ...Object.entries(taskState).map(([value, label]) => ({ value: value as TaskState, label })),
];
const stateId = useId();
const projectId = useId();
const stateSelect = ref<{ focus(): void } | null>(null);

const projects = computed(() => [...new Set(props.tasks.items.map((t) => t.task.project))].sort());
const shown = computed(() =>
  props.tasks.items
    .filter(
      ({ task }) =>
        (state.value === "" || task.state === state.value) &&
        (project.value === "" || task.project === project.value),
    )
    .map((tracked) => ({ ...tracked, runsOn: executionEnvironment(tracked) })),
);

function clear(): void {
  state.value = "";
  project.value = "";
  // The button leaves with the empty result.
  stateSelect.value?.focus();
}
</script>

<template>
  <PageHeader v-if="!embedded">
    <template #actions><a class="btn primary" :href="href('tasks', 'new')">{{ text.newTask }}</a></template>
  </PageHeader>
  <p v-if="tasks.missing.length" class="reason">{{ text.missing(tasks.missing.join(", ")) }}</p>
  <p v-if="tasks.items.length === 0" class="detail">{{ text.noTaskYet }}</p>
  <template v-else>
    <div class="filters">
      <p>
        <label :for="stateId">{{ text.filterState }}</label>
        <SelectBox :id="stateId" ref="stateSelect" v-model="state" :options="states" />
      </p>
      <p>
        <label :for="projectId">{{ text.filterProject }}</label>
        <SelectBox
          :id="projectId"
          v-model="project"
          :options="[{ value: '', label: text.allProjects }, ...projects.map((name) => ({ value: name, label: name }))]"
        />
      </p>
      <p role="status" class="detail">{{ text.taskCount(shown.length) }}</p>
    </div>
    <template v-if="shown.length === 0">
      <p><strong>{{ text.noResultFound }}</strong></p>
      <p class="detail">{{ text.noTaskMatches }}</p>
      <p><BaseButton @click="clear">{{ text.clearFilters }}</BaseButton></p>
    </template>
    <div v-else class="scroll" role="region" tabindex="0" :aria-label="text.sections.tasks">
      <table>
        <caption class="visually-hidden">{{ text.sections.tasks }}</caption>
        <thead>
          <tr><th v-for="column in text.taskColumns" :key="column" scope="col">{{ column }}</th></tr>
        </thead>
        <tbody>
          <tr v-for="{ orchestrator, task, runsOn } in shown" :key="`${orchestrator}/${task.id}`">
            <th scope="row">
              <a :href="href('tasks', `${orchestrator}/${task.id}`)">{{ task.title }}</a>
              <span class="detail mono">{{ text.branchLevel(task.branch, task.level, task.state === 'waiting') }}</span>
            </th>
            <td>{{ task.project }}</td>
            <td>
              <StatePill :task="taskBadge(task).look">{{ taskBadge(task).label }}</StatePill>
              <span v-if="task.state === 'running'" class="detail">{{ text.percent(task.progress.percent) }}</span>
              <span v-if="task.waiting_reason && !phaseOf(task)" class="detail">{{ text.waitsFor(waitingReason[task.waiting_reason]) }}</span>
            </td>
            <td>
              <template v-if="task.model">{{ task.model }}</template>
              <template v-else-if="task.level === 5 && task.waiting_reason === 'approval'">{{ text.level5Pending }}</template>
              <span v-else class="detail">{{ text.noModel }}</span>
            </td>
            <td>
              <a v-if="runsOn" :href="href('environments', runsOn)">{{ runsOn }}</a>
              <span v-else class="detail">{{ text.automatic }}</span>
            </td>
            <td>
              <a v-if="task.workspace && runsOn" :href="href('workspaces', `${runsOn}/${task.workspace}`)">{{ task.branch ?? task.workspace }}</a>
              <span v-else class="detail">{{ text.noWorkspaceYet }}</span>
            </td>
            <td><TaskLinks :tracked="{ orchestrator, task }" :environments="environments" /></td>
          </tr>
        </tbody>
      </table>
    </div>
  </template>
</template>
