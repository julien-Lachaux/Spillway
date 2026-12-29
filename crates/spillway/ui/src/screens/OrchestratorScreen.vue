<script setup lang="ts">
import BaseCard from "../components/BaseCard.vue";
import DataTable from "../components/DataTable.vue";
import EmptyState from "../components/EmptyState.vue";
import PageHeader from "../components/PageHeader.vue";
import { computed } from "vue";

import ProjectPlace from "../components/ProjectPlace.vue";
import StatePill from "../components/StatePill.vue";
import TabGroup from "../components/TabGroup.vue";
import WorkstationOrchestrator from "../components/WorkstationOrchestrator.vue";
import type { DataClient } from "../data/client";
import type { Collected, EnvironmentSnapshot, Orchestrator, TrackedTask } from "../data/types";
import { dateTime } from "../format";
import { orchestratorProjects } from "../model";
import { href } from "../route";
import { emptyText, orchestratorText, rulesText, text } from "../strings";
import TasksScreen from "./TasksScreen.vue";

const props = defineProps<{
  client: DataClient;
  environments: EnvironmentSnapshot[];
  /** `null`: they could not be read. */
  orchestrators: Orchestrator[] | null;
  tasks: Collected<TrackedTask>;
  /** `projects` or `processes`: the tab shown. */
  tab: string | null;
}>();
/** Another tab is chosen: the address follows, so that links and the menu change it too. */
defineEmits<{ turn: [tab: string] }>();

/** Running orchestrators of environments that answer: a move needs both ends. */
const able = computed(() =>
  (props.orchestrators ?? [])
    .filter(
      (o) =>
        o.state === "running" &&
        props.environments.some((e) => e.name === o.environment && e.status === "ok"),
    )
    .map((o) => o.environment),
);
const targets = (from: string) =>
  able.value.includes(from) ? able.value.filter((name) => name !== from) : [];

const projects = computed(() =>
  orchestratorProjects(props.orchestrators ?? [], props.tasks.items),
);
/** What a process works on: not the projects stopped alone. */
const worked = (one: Orchestrator) => one.projects.filter((name) => !one.stopped.includes(name));
const where = (environment: string) =>
  environment === "local" ? text.workstation : text.serviceOn(environment);
const opened = computed(() =>
  props.tab === "projects" || props.tab === "processes" ? props.tab : "tasks",
);
</script>

<template>
  <PageHeader>
    <template #actions><a class="btn primary" :href="href('tasks', 'new')">{{ text.newTask }}</a></template>
  </PageHeader>
  <WorkstationOrchestrator :client="client" :environments="environments" :orchestrators="orchestrators" :tasks="tasks.items" />
  <TabGroup
    :model-value="opened"
    :label="text.orchestratorTabs"
    :tabs="[
      { value: 'tasks', label: text.tabTasks, count: `(${tasks.items.length})` },
      { value: 'projects', label: text.tabProjects, count: `(${projects.length})` },
      { value: 'processes', label: text.tabProcesses, count: `(${orchestrators?.length ?? 0})` },
    ]"
    @update:model-value="$emit('turn', $event)"
  >
    <template #tasks>
      <TasksScreen :tasks="tasks" :environments="environments" embedded />
    </template>

    <template #projects>
      <p v-if="orchestrators === null" class="reason">{{ text.unknown }}</p>
      <EmptyState v-else-if="projects.length === 0" :title="emptyText.orchestrated.title">
        {{ emptyText.orchestrated.why }}
        <template #actions>
          <a class="btn" :href="href('projects')">{{ rulesText.toProjects }}</a>
        </template>
      </EmptyState>
      <template v-else>
        <BaseCard v-for="project in projects" :key="`${project.orchestrator.environment}/${project.name}`" class="project">
          <div class="card-head">
            <h2><a :href="href('projects', project.name)">{{ project.name }}</a></h2>
            <StatePill :state="project.state === 'running' ? 'running' : 'stopped'">
              {{ project.state === "running" ? text.activeOrchestrator : text.orchestratorState[project.state] }}
            </StatePill>
          </div>
          <p v-if="project.state === 'stopped'" class="detail">{{ orchestratorText.notDistributed }}</p>
          <p v-else class="detail">
            {{ text.orchestratorRuns(where(project.orchestrator.environment), project.orchestrator.since ? dateTime(project.orchestrator.since) : null, project.count("running")) }}
          </p>
          <ProjectPlace
            :client="client"
            :project="project.name"
            :from="project.orchestrator.environment"
            :stopped="project.stopped"
            :targets="targets(project.orchestrator.environment)"
            :at-work="project.atWork"
            :blocked="able.includes(project.orchestrator.environment) ? undefined : orchestratorText.silent"
          />
        </BaseCard>
      </template>
    </template>

    <template #processes>
      <p v-if="orchestrators === null" class="reason">{{ text.unknown }}</p>
      <EmptyState v-else-if="orchestrators.length === 0" :title="emptyText.processes.title">
        {{ emptyText.processes.why }}
      </EmptyState>
      <template v-else>
        <DataTable :caption="text.tabProcesses" :columns="text.processColumns">
          <tr v-for="one in orchestrators" :key="one.environment">
            <th scope="row">
              <span class="mono">spillway-orchestrator</span>
              <span class="detail">{{ one.version ?? text.unknown }}</span>
            </th>
            <td><a :href="href('environments', one.environment)">{{ where(one.environment) }}</a></td>
            <td>
              <StatePill :state="one.state === 'running' ? 'running' : 'stopped'">{{ text.orchestratorState[one.state] }}</StatePill>
            </td>
            <td>{{ one.since ? dateTime(one.since) : "—" }}</td>
            <td>
              <ul v-if="worked(one).length" class="chips">
                <li v-for="name in worked(one)" :key="name" class="chip"><a :href="href('projects', name)">{{ name }}</a></li>
              </ul>
              <span v-else class="detail">{{ text.noResult }}</span>
            </td>
          </tr>
        </DataTable>
        <p class="detail">{{ text.processNote }}</p>
      </template>
    </template>
  </TabGroup>
</template>
