<script setup lang="ts">
import { computed, ref } from "vue";

import { usePerform } from "../actions";
import LoadGauge from "../components/LoadGauge.vue";
import ResourceMeasures from "../components/ResourceMeasures.vue";
import StatusBadge from "../components/StatusBadge.vue";
import type { DataClient } from "../data/client";
import type { EnvironmentSnapshot, Issue, Run } from "../data/types";
import { dateTime } from "../format";
import { useLoad } from "../load";
import { describe, environmentName, hasRole, workspaceLoad } from "../model";
import { href } from "../route";
import { role, text } from "../strings";

const props = defineProps<{
  client: DataClient;
  environments: EnvironmentSnapshot[];
  issues: Issue[];
}>();

const waiting = computed(() => props.issues.map((i) => ({ ...i, ...describe(i) })));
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
const perform = usePerform();
const markFailure = ref<string | null>(null);
async function markRead(id: string): Promise<void> {
  markFailure.value = null;
  try {
    await perform(() => props.client.markRead([id]), text.markedRead);
  } catch (error) {
    markFailure.value = error instanceof Error ? error.message : String(error);
  }
}
/** No runner answered: what they run is not known to be nothing. */
const unanswered = computed(() => !!runs.value?.missing && runs.value.missing === runs.value.of.size);
const count = (list: Run[], state: Run["state"]) => list.filter((r) => r.state === state).length;
const runsOf = (environment: EnvironmentSnapshot) => runs.value?.of.get(environment.name ?? "");
</script>

<template>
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

  <section aria-labelledby="overview-attention">
    <h2 id="overview-attention">{{ text.attention }}</h2>
    <p v-if="markFailure" role="alert" class="reason">{{ text.actionFailed(markFailure) }}</p>
    <p v-if="waiting.length === 0" class="detail">{{ text.nothingToDo }}</p>
    <ul v-else class="issues">
      <li v-for="issue in waiting" :key="issue.id" :data-severity="issue.severity">
        <span class="badge" :data-severity="issue.severity">{{ text.severity[issue.severity] }}</span>
        <div>
          <strong>{{ issue.title }}</strong>
          <span class="detail">{{ issue.detail }}</span>
        </div>
        <a v-if="issue.href" :href="issue.href" :aria-label="text.seeAbout(issue.title)">{{ text.see }}</a>
        <!-- Kept once read, so that the focus stays on it. -->
        <button
          type="button"
          :aria-disabled="issue.read"
          :aria-label="issue.read ? text.isReadAbout(issue.title) : text.markReadAbout(issue.title)"
          @click="issue.read || markRead(issue.id)"
        >
          {{ issue.read ? text.isRead : text.markRead }}
        </button>
      </li>
    </ul>
  </section>
</template>
