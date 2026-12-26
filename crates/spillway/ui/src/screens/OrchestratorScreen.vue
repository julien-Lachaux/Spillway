<script setup lang="ts">
import PageHeader from "../components/PageHeader.vue";
import { TabsContent, TabsList, TabsRoot, TabsTrigger } from "reka-ui";
import { computed } from "vue";

import MoveProject from "../components/MoveProject.vue";
import type { DataClient } from "../data/client";
import type { Collected, EnvironmentSnapshot, Orchestrator, TrackedTask } from "../data/types";
import { dateTime } from "../format";
import { orchestratorProjects } from "../model";
import { href } from "../route";
import { text } from "../strings";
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
  <TabsRoot :model-value="opened" activation-mode="automatic" @update:model-value="$emit('turn', String($event))">
    <TabsList class="tabs" :aria-label="text.orchestratorTabs">
      <TabsTrigger value="tasks">{{ text.tabTasks }} ({{ tasks.items.length }})</TabsTrigger>
      <TabsTrigger value="projects">{{ text.tabProjects }} ({{ projects.length }})</TabsTrigger>
      <TabsTrigger value="processes">{{ text.tabProcesses }} ({{ orchestrators?.length ?? 0 }})</TabsTrigger>
    </TabsList>

    <TabsContent value="tasks">
      <TasksScreen :tasks="tasks" :environments="environments" embedded />
    </TabsContent>

    <TabsContent value="projects">
      <p v-if="orchestrators === null" class="reason">{{ text.unknown }}</p>
      <p v-else-if="projects.length === 0" class="detail">{{ text.noOrchestrator }}</p>
      <template v-else>
        <section v-for="project in projects" :key="`${project.orchestrator.environment}/${project.name}`" class="card project">
          <div class="card-head">
            <h2><a :href="href('projects', project.name)">{{ project.name }}</a></h2>
            <span class="badge" :data-state="project.orchestrator.state === 'running' ? 'running' : 'stopped'">
              {{ project.orchestrator.state === "running" ? text.activeOrchestrator : text.orchestratorState[project.orchestrator.state] }}
            </span>
          </div>
          <p class="detail">
            {{ text.orchestratorRuns(where(project.orchestrator.environment), project.orchestrator.since ? dateTime(project.orchestrator.since) : null, project.count("running")) }}
          </p>
          <MoveProject
            v-if="targets(project.orchestrator.environment).length"
            :client="client"
            :project="project.name"
            :from="project.orchestrator.environment"
            :targets="targets(project.orchestrator.environment)"
          />
          <p v-else class="detail">{{ text.noOtherOrchestrator }}</p>
          <p class="detail">{{ text.stopNotYet }}</p>
        </section>
      </template>
    </TabsContent>

    <TabsContent value="processes">
      <p v-if="orchestrators === null" class="reason">{{ text.unknown }}</p>
      <p v-else-if="orchestrators.length === 0" class="detail">{{ text.noOrchestrator }}</p>
      <template v-else>
        <div class="scroll" role="region" tabindex="0" :aria-label="text.tabProcesses">
          <table>
            <caption class="visually-hidden">{{ text.tabProcesses }}</caption>
            <thead>
              <tr><th v-for="column in text.processColumns" :key="column" scope="col">{{ column }}</th></tr>
            </thead>
            <tbody>
              <tr v-for="one in orchestrators" :key="one.environment">
                <th scope="row">
                  <span class="mono">spillway-orchestrator</span>
                  <span class="detail">{{ one.version ?? text.unknown }}</span>
                </th>
                <td><a :href="href('environments', one.environment)">{{ where(one.environment) }}</a></td>
                <td>
                  <span class="badge" :data-state="one.state === 'running' ? 'running' : 'stopped'">{{ text.orchestratorState[one.state] }}</span>
                </td>
                <td>{{ one.since ? dateTime(one.since) : "—" }}</td>
                <td>
                  <ul v-if="one.projects.length" class="chips">
                    <li v-for="name in one.projects" :key="name" class="chip"><a :href="href('projects', name)">{{ name }}</a></li>
                  </ul>
                  <span v-else class="detail">{{ text.noResult }}</span>
                </td>
              </tr>
            </tbody>
          </table>
        </div>
        <p class="detail">{{ text.processNote }}</p>
      </template>
    </TabsContent>
  </TabsRoot>
</template>
