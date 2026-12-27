<script setup lang="ts">
import BaseCard from "../components/BaseCard.vue";
import PageHeader from "../components/PageHeader.vue";
import { TabsContent, TabsList, TabsRoot, TabsTrigger } from "reka-ui";
import { computed } from "vue";

import ProjectPlace from "../components/ProjectPlace.vue";
import StatePill from "../components/StatePill.vue";
import type { DataClient } from "../data/client";
import type { Collected, EnvironmentSnapshot, Orchestrator, TrackedTask } from "../data/types";
import { dateTime } from "../format";
import { orchestratorProjects } from "../model";
import { href } from "../route";
import { orchestratorText, text } from "../strings";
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
  <TabsRoot :model-value="opened" activation-mode="automatic" @update:model-value="$emit('turn', String($event))">
    <TabsList class="tabs" :aria-label="text.orchestratorTabs">
      <TabsTrigger value="tasks">{{ text.tabTasks }} <span class="tab-count">({{ tasks.items.length }})</span></TabsTrigger>
      <TabsTrigger value="projects">{{ text.tabProjects }} <span class="tab-count">({{ projects.length }})</span></TabsTrigger>
      <TabsTrigger value="processes">{{ text.tabProcesses }} <span class="tab-count">({{ orchestrators?.length ?? 0 }})</span></TabsTrigger>
    </TabsList>

    <TabsContent value="tasks">
      <TasksScreen :tasks="tasks" :environments="environments" embedded />
    </TabsContent>

    <TabsContent value="projects">
      <p v-if="orchestrators === null" class="reason">{{ text.unknown }}</p>
      <p v-else-if="projects.length === 0" class="detail">{{ text.noOrchestrator }}</p>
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
            </tbody>
          </table>
        </div>
        <p class="detail">{{ text.processNote }}</p>
      </template>
    </TabsContent>
  </TabsRoot>
</template>
