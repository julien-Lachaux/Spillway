<script setup lang="ts">
import BaseButton from "../components/BaseButton.vue";
import BranchLink from "../components/BranchLink.vue";
import DataTable from "../components/DataTable.vue";
import EmptyState from "../components/EmptyState.vue";
import FormField from "../components/FormField.vue";
import PageHeader from "../components/PageHeader.vue";
import { computed, ref } from "vue";

import SelectBox from "../components/SelectBox.vue";
import StatePill from "../components/StatePill.vue";
import TaskLinks from "../components/TaskLinks.vue";
import type { Collected, EnvironmentSnapshot, TaskState, TrackedTask } from "../data/types";
import { executionEnvironment, phaseOf } from "../model";
import { useGithub } from "../github";
import { href } from "../route";
import { taskBadge } from "../publication";
import { emptyText, taskState, text, waitingReason } from "../strings";

const github = useGithub();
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
  <EmptyState v-if="tasks.items.length === 0" :title="emptyText.tasks.title">
    {{ emptyText.tasks.why }}
    <template #actions>
      <a class="btn primary" :href="href('tasks', 'new')">{{ text.newTask }}</a>
    </template>
  </EmptyState>
  <template v-else>
    <div class="filters">
      <p>
        <FormField :label="text.filterState" v-slot="field">
          <SelectBox v-bind="field" ref="stateSelect" v-model="state" :options="states" />
        </FormField>
      </p>
      <p>
        <FormField :label="text.filterProject" v-slot="field">
          <SelectBox
            v-bind="field"
            v-model="project"
            :options="[{ value: '', label: text.allProjects }, ...projects.map((name) => ({ value: name, label: name }))]"
          />
        </FormField>
      </p>
      <p role="status" class="detail">{{ text.taskCount(shown.length) }}</p>
    </div>
    <EmptyState v-if="shown.length === 0" :title="text.noResultFound">
      {{ text.noTaskMatches }}
      <template #actions>
        <BaseButton @click="clear">{{ text.clearFilters }}</BaseButton>
      </template>
    </EmptyState>
    <DataTable v-else :caption="text.sections.tasks" :columns="text.taskColumns">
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
          <span v-if="task.branch" class="detail"><BranchLink beside :branch="task.branch" v-bind="github.taskBranch(runsOn, task)" /></span>
        </td>
        <td><TaskLinks :tracked="{ orchestrator, task }" :environments="environments" /></td>
      </tr>
    </DataTable>
  </template>
</template>
