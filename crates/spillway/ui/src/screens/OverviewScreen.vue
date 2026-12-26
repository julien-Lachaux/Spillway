<script setup lang="ts">
import PageHeader from "../components/PageHeader.vue";
import { computed } from "vue";

import IssueList from "../components/IssueList.vue";
import LoadGauge from "../components/LoadGauge.vue";
import ResourceMeasures from "../components/ResourceMeasures.vue";
import StatusBadge from "../components/StatusBadge.vue";
import type { DataClient } from "../data/client";
import type {
  Collected,
  EnvironmentSnapshot,
  Issue,
  Orchestrator,
  Run,
  TrackedTask,
} from "../data/types";
import { dateTime } from "../format";
import { useLoad } from "../load";
import { environmentName, hasRole, orchestratorProjects, workspaceLoad } from "../model";
import { href } from "../route";
import { role, text } from "../strings";

const props = defineProps<{
  client: DataClient;
  environments: EnvironmentSnapshot[];
  issues: Issue[];
  /** `null`: they could not be read. */
  orchestrators: Orchestrator[] | null;
  tasks: Collected<TrackedTask>;
}>();

const projects = computed(() =>
  orchestratorProjects(props.orchestrators ?? [], props.tasks.items),
);

const waiting = computed(() => props.issues);
const critical = computed(() => props.issues.filter((i) => i.severity === "danger").length);
const load = computed(() => workspaceLoad(props.environments));

/** Runs of each runner that answers, by environment name. */
const runs = useLoad(async () => {
  const runners = props.environments.filter((e) => e.name !== null && hasRole(e, "runner"));
  // Old runs are not counted: a silent runner is one without an answer.
  const answers = await Promise.all(
    runners.map((e) =>
      props.client.listRuns(e.name!).then(
        (r) => (r.observed_at === null ? r.items : null),
        () => null,
      ),
    ),
  );
  return {
    missing: answers.filter((a) => a === null).length,
    all: answers.flatMap((a) => a ?? []),
    of: new Map<string, Run[] | null>(runners.map((e, i) => [e.name!, answers[i] ?? null])),
  };
});
/** No runner answered: what they run is not known to be nothing. */
const unanswered = computed(() => !!runs.value?.missing && runs.value.missing === runs.value.of.size);
const count = (list: Run[], state: Run["state"]) => list.filter((r) => r.state === state).length;
const runsOf = (environment: EnvironmentSnapshot) => runs.value?.of.get(environment.name ?? "");
</script>

<template>
  <PageHeader>
    <template #actions>
      <a class="btn primary" :href="href('workspaces', 'new')">{{ text.newWorkspace }}</a>
      <a class="btn" :href="href('tasks', 'new')">{{ text.newTask }}</a>
    </template>
  </PageHeader>
  <ul class="tiles" :aria-label="text.indicators">
    <li class="tile">
      <span class="detail">{{ text.attention }}</span>
      <span class="tile-value">{{ waiting.length }}</span>
      <span class="detail">{{ text.critical(critical) }}</span>
    </li>
    <li class="tile">
      <a class="detail" :href="href('workspaces')">{{ text.workspacesTile }}</a>
      <span class="tile-value">{{ load.used }} / {{ load.limit }}</span>
      <span class="detail">{{ text.devEnvironments(load.count) }}</span>
    </li>
    <li class="tile">
      <a class="detail" :href="href('runners')">{{ text.runs }}</a>
      <template v-if="runs && unanswered">
        <span class="tile-value">{{ text.runsUnknown }}</span>
        <span class="detail">{{ text.runsMissing(runs.missing) }}</span>
      </template>
      <template v-else-if="runs">
        <span class="tile-value">{{ count(runs.all, "running") + count(runs.all, "waiting") }}</span>
        <span class="detail">{{ text.runsDetail(count(runs.all, "running"), count(runs.all, "waiting")) }}</span>
        <span v-if="runs.missing" class="detail">{{ text.runsMissing(runs.missing) }}</span>
      </template>
      <span v-else class="tile-value">{{ runs === null ? text.runsUnknown : text.loadingValue }}</span>
    </li>
  </ul>

  <section aria-labelledby="overview-environments">
    <h2 id="overview-environments">{{ text.sections.environments }}</h2>
    <ul class="cards">
      <li v-for="environment in environments" :key="environmentName(environment)" class="card">
        <div class="card-head">
          <h3>
            <a v-if="environment.name !== null" :href="href('environments', environment.name)">{{ environment.name }}</a>
            <template v-else>{{ environment.address }}</template>
          </h3>
          <StatusBadge :status="environment.status" />
        </div>
        <p v-if="environment.version" class="detail mono">spillway-env {{ environment.version }}</p>
        <ul v-if="environment.info?.roles" class="chips">
          <li v-for="name in environment.info.roles" :key="name" class="chip">{{ role[name] }}</li>
        </ul>
        <LoadGauge
          v-if="environment.info && environment.workspaces && hasRole(environment, 'dev')"
          :label="text.workspacesLabel"
          :used="environment.workspaces.length"
          :limit="environment.info.limits.max_workspaces"
          :description="text.workspacesGauge(environment.workspaces.length, environment.info.limits.max_workspaces)"
        >
          <span v-if="environment.workspaces.length >= environment.info.limits.max_workspaces" class="alert">
            {{ text.limitReached }}
          </span>
        </LoadGauge>
        <LoadGauge
          v-if="runsOf(environment) && environment.info?.limits.max_runs"
          :label="text.runs"
          :used="count(runsOf(environment)!, 'running')"
          :limit="environment.info.limits.max_runs"
          :description="text.runsGauge(count(runsOf(environment)!, 'running'), environment.info.limits.max_runs)"
        />
        <ResourceMeasures :client="client" :environment="environment" />
        <p v-if="environment.status !== 'ok' && environment.last_contact" class="detail">
          {{ text.lastContact }} :
          <time :datetime="environment.last_contact">{{ dateTime(environment.last_contact) }}</time>
        </p>
      </li>
    </ul>
  </section>

  <section aria-labelledby="overview-orchestrator">
    <h2 id="overview-orchestrator">{{ text.sections.orchestrator }}</h2>
    <p><a :href="href('orchestrator')">{{ text.openOrchestrator }}</a></p>
    <p v-if="orchestrators === null" class="reason">{{ text.unknown }}</p>
    <p v-else-if="projects.length === 0" class="detail">{{ text.noOrchestrator }}</p>
    <ul v-else class="cards">
      <li v-for="project in projects" :key="`${project.orchestrator.environment}/${project.name}`" class="card">
        <div class="card-head">
          <h3><a :href="href('projects', project.name)">{{ project.name }}</a></h3>
          <span class="badge" :data-state="project.orchestrator.state === 'running' ? 'running' : 'stopped'">
            {{ project.orchestrator.state === "running" ? text.activeOrchestrator : text.orchestratorState[project.orchestrator.state] }}
          </span>
        </div>
        <p class="detail">
          {{ project.orchestrator.environment === "local" ? text.workstation : text.serviceOn(project.orchestrator.environment) }}
        </p>
        <p class="detail">
          {{ project.total ? text.projectTasks(project.count("running"), project.count("waiting"), project.count("review"), project.count("failed")) : text.noProjectTask }}
        </p>
      </li>
    </ul>
    <p v-if="tasks.missing.length" class="reason">{{ text.missing(tasks.missing.join(", ")) }}</p>
  </section>

  <section aria-labelledby="overview-attention">
    <h2 id="overview-attention">{{ text.attention }}</h2>
    <p v-if="waiting.length === 0" class="detail">{{ text.nothingToDo }}</p>
    <IssueList v-else :client="client" :issues="waiting" />
  </section>
</template>
