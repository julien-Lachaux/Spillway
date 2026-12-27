<script setup lang="ts">
import PageHeader from "../components/PageHeader.vue";
import { computed } from "vue";

import LoadGauge from "../components/LoadGauge.vue";
import ResourceMeasures from "../components/ResourceMeasures.vue";
import RolePills from "../components/RolePills.vue";
import StatePill from "../components/StatePill.vue";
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
import { dateTime, shortTime } from "../format";
import { useLoad } from "../load";
import {
  describe,
  environmentName,
  hasRole,
  issueTarget,
  orchestratorProjects,
  workspaceLoad,
} from "../model";
import { href } from "../route";
import { overviewText, text } from "../strings";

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
const states = ["running", "waiting", "review", "publish", "failed"] as const;
/** What a project has, leaving out what it has none of. */
const tally = (project: (typeof projects.value)[number]) =>
  states
    .filter((state) => project.count(state))
    .map((state) => `${project.count(state)} ${overviewText.projectTasks[state]}`)
    .join(" · ");

const waiting = computed(() =>
  props.issues.map((i) => ({ ...i, ...describe(i), target: issueTarget(i) })),
);
const critical = computed(() => props.issues.filter((i) => i.severity === "danger").length);
const load = computed(() => workspaceLoad(props.environments));
const loadPercent = computed(() =>
  load.value.limit > 0 ? Math.min(100, (load.value.used / load.value.limit) * 100) : 0,
);
const taskCount = (state: string) => props.tasks.items.filter((t) => t.task.state === state).length;
/** No task was read from any orchestrator: what they do is not known to be nothing. */
const tasksUnknown = computed(() => !!props.tasks.missing.length && !props.tasks.items.length);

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
  <ul class="tiles kpis" :aria-label="text.indicators">
    <li class="tile">
      <span class="detail">{{ text.attention }}</span>
      <span class="tile-value">{{ waiting.length }}</span>
      <span class="detail" :class="{ critical }">{{ waiting.length ? text.critical(critical) : overviewText.nothingWaiting }}</span>
    </li>
    <li class="tile">
      <a class="detail" :href="href('workspaces')">{{ text.workspacesTile }}</a>
      <span class="tile-value">{{ load.used }} <small>/ {{ load.limit }}</small></span>
      <span class="detail">{{ text.devEnvironments(load.count) }}</span>
      <svg class="gauge wide" :data-full="load.used >= load.limit" viewBox="0 0 100 6" preserveAspectRatio="none" role="img" :aria-label="text.workspacesGauge(load.used, load.limit)">
        <rect class="gauge-track" width="100" height="6" />
        <rect class="gauge-fill" :width="loadPercent" height="6" />
      </svg>
    </li>
    <li class="tile">
      <a class="detail" :href="href('orchestrator')">{{ overviewText.tasksTile }}</a>
      <span class="tile-value">{{ tasksUnknown ? text.runsUnknown : taskCount("running") }}</span>
      <span v-if="!tasksUnknown" class="detail">{{ overviewText.tasksDetail(taskCount("waiting"), taskCount("review")) }}</span>
      <span v-if="tasks.missing.length" class="detail">{{ overviewText.unanswered(tasks.missing.length) }}</span>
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
    <div class="section-head">
      <h2 id="overview-environments">{{ text.sections.environments }}</h2>
      <a class="btn ghost" :href="href('environments')">{{ overviewText.allEnvironments }}</a>
    </div>
    <ul class="cards">
      <li v-for="environment in environments" :key="environmentName(environment)" class="card" :class="{ 'is-stale': environment.status === 'stale' }">
        <div class="card-head">
          <div>
            <h3>
              <a v-if="environment.name !== null" :href="href('environments', environment.name)">{{ environment.name }}</a>
              <template v-else>{{ environment.address }}</template>
            </h3>
            <p v-if="environment.version" class="detail mono">spillway-env {{ environment.version }}</p>
            <span v-if="environment.status === 'stale' && environment.last_contact" class="stale-tag">
              {{ overviewText.staleAt(shortTime(environment.last_contact)) }}
            </span>
          </div>
          <StatusBadge :status="environment.status" />
        </div>
        <RolePills v-if="environment.info?.roles" :roles="environment.info.roles" />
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
        >
          <span v-if="count(runsOf(environment)!, 'waiting')" class="detail">
            {{ overviewText.waitingRuns(count(runsOf(environment)!, "waiting")) }}
          </span>
        </LoadGauge>
        <ResourceMeasures :client="client" :environment="environment" />
        <p v-if="environment.status !== 'ok' && environment.last_contact" class="detail">
          {{ text.lastContact }} :
          <time :datetime="environment.last_contact">{{ dateTime(environment.last_contact) }}</time>
        </p>
      </li>
    </ul>
  </section>

  <section aria-labelledby="overview-orchestrator">
    <div class="section-head">
      <h2 id="overview-orchestrator">{{ text.sections.orchestrator }}</h2>
      <a class="btn ghost" :href="href('orchestrator')">{{ text.openOrchestrator }}</a>
    </div>
    <p v-if="orchestrators === null" class="reason">{{ text.unknown }}</p>
    <p v-else-if="projects.length === 0" class="detail">{{ text.noOrchestrator }}</p>
    <ul v-else class="cards">
      <li v-for="project in projects" :key="`${project.orchestrator.environment}/${project.name}`" class="card">
        <div class="card-head">
          <h3><a :href="href('projects', project.name)">{{ project.name }}</a></h3>
          <StatePill :state="project.state === 'running' ? 'running' : 'stopped'">
            {{ project.state === "running" ? text.activeOrchestrator : text.orchestratorState[project.state] }}
          </StatePill>
        </div>
        <p class="detail">
          {{ project.orchestrator.environment === "local" ? text.workstation : text.serviceOn(project.orchestrator.environment) }}
        </p>
        <p v-if="tally(project)">{{ tally(project) }}</p>
        <p v-else class="detail">{{ text.noProjectTask }}</p>
      </li>
    </ul>
    <p v-if="tasks.missing.length" class="reason">{{ text.missing(tasks.missing.join(", ")) }}</p>
  </section>

  <section aria-labelledby="overview-attention">
    <div class="section-head">
      <h2 id="overview-attention">
        {{ text.attention }}
        <span v-if="waiting.length" class="detail">{{ overviewText.attentionCount(waiting.length) }}</span>
      </h2>
    </div>
    <p v-if="waiting.length === 0" class="detail">{{ text.nothingToDo }}</p>
    <ul v-else class="todo">
      <li v-for="issue in waiting" :key="issue.id">
        <span class="rail" :data-severity="issue.severity" aria-hidden="true"></span>
        <div>
          <span class="visually-hidden">{{ text.severity[issue.severity] }} : </span>
          <strong>{{ issue.title }}</strong>
          <span class="detail">{{ issue.detail }}</span>
        </div>
        <a v-if="issue.target" class="btn" :href="issue.target.href" :aria-label="overviewText.seeAbout(issue.target.label, issue.title)">{{ issue.target.label }}</a>
      </li>
    </ul>
  </section>
</template>
