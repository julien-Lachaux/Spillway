<script setup lang="ts">
import BaseBanner from "../components/BaseBanner.vue";
import BaseCard from "../components/BaseCard.vue";
import EmptyState from "../components/EmptyState.vue";
import PageHeader from "../components/PageHeader.vue";
import { computed, nextTick, ref, shallowRef, watch } from "vue";

import ActionButton from "../components/ActionButton.vue";
import IdentityCard from "../components/IdentityCard.vue";
import Leftovers from "../components/Leftovers.vue";
import LoadGauge from "../components/LoadGauge.vue";
import RepositoryTable from "../components/RepositoryTable.vue";
import ResourceMeasures from "../components/ResourceMeasures.vue";
import RunTable from "../components/RunTable.vue";
import RolePills from "../components/RolePills.vue";
import RolesDialog from "../components/RolesDialog.vue";
import RunnerDialog from "../components/RunnerDialog.vue";
import StatePill from "../components/StatePill.vue";
import StatusBadge from "../components/StatusBadge.vue";
import TabGroup, { type Tab } from "../components/TabGroup.vue";
import TechnicalDetail from "../components/TechnicalDetail.vue";
import TrustedRepositories from "../components/TrustedRepositories.vue";
import RemoveMerged from "../components/RemoveMerged.vue";
import WorkspaceTable from "../components/WorkspaceTable.vue";
import type { DataClient } from "../data/client";
import type { EnvironmentSnapshot, Orchestrator, Reading, Route, TrackedTask, Worktree } from "../data/types";
import ErrorHelp from "../documentation/ErrorHelp.vue";
import { environmentReason } from "../failure";
import { dateTime } from "../format";
import { useLoad } from "../load";
import { feeders, hasRole } from "../model";
import { href } from "../route";
import {
  autoUpdate,
  checkFailure,
  checkName,
  detailText,
  emptyText,
  environmentStatus,
  envSettingsText,
  roleHelp,
  rulesText,
  text,
  updateState,
  warningText,
} from "../strings";

const props = defineProps<{
  client: DataClient;
  environments: EnvironmentSnapshot[];
  environment: EnvironmentSnapshot & { name: string };
  /** Those of every orchestrator that answers: some go from view with their orchestrator. */
  tasks: TrackedTask[];
  orchestrators: Orchestrator[];
  /** The tab to open on. */
  part: string | null;
}>();

async function remove(): Promise<void> {
  await props.client.removeEnvironment(props.environment.name);
  // This screen is about what is gone: leave it before the data is read again.
  const moved = new Promise((done) => window.addEventListener("hashchange", done, { once: true }));
  location.hash = href("environments");
  await moved;
  await nextTick();
}

const info = computed(() => props.environment.info);
const absent = computed(() => props.environment.status === "absent");
const dev = computed(() => hasRole(props.environment, "dev"));
const runner = computed(() => hasRole(props.environment, "runner"));
const runs = useLoad(async () =>
  runner.value
    ? props.client.listRuns(props.environment.name)
    : { items: [], observed_at: null },
);
/** `null` unless the answer is current: old runs are not counted as running. */
const running = computed(() =>
  runs.value && runs.value.observed_at === null
    ? runs.value.items.filter((r) => r.state === "running").length
    : null,
);
const waiting = computed(() =>
  runs.value && runs.value.observed_at === null
    ? runs.value.items.filter((r) => r.state === "waiting").length
    : null,
);

/** Kept shown while they are read again; `null`: unknown, `undefined`: in progress. */
const worktrees = shallowRef<Reading<Worktree> | null>();
const routes = shallowRef<Route[] | null>();
let asked = 0;
async function list(): Promise<void> {
  const mine = ++asked;
  const { name } = props.environment;
  const [trees, urls] = dev.value
    ? await Promise.all([
        props.client.listWorktrees(name).catch(() => null),
        props.client.listRoutes(name).catch(() => null),
      ])
    : [null, null];
  if (mine !== asked) return;
  worktrees.value = trees;
  routes.value = urls;
}
watch(() => props.environment, list, { immediate: true });
/** A removed row is gone before the action is announced, so that the focus is put back. */
async function removeAndList(remove: () => Promise<void>): Promise<void> {
  try {
    await remove();
  } finally {
    await list();
  }
}
const answering = () => props.environment.status === "ok";
const leftovers = computed(() => {
  const { name } = props.environment;
  return {
    worktrees: (worktrees.value?.items ?? [])
      .filter((t) => t.workspace === null && !t.main)
      .map((worktree) => ({ name, worktree, readAt: worktrees.value!.observed_at })),
    routes: (routes.value ?? [])
      .filter((r) => r.workspace === null)
      .map((route) => ({ name, route })),
    unchecked:
      worktrees.value !== undefined && (routes.value === null || worktrees.value?.observed_at !== null)
        ? [name]
        : [],
  };
});

const senders = computed(() =>
  feeders(props.environments, props.environment.name).flatMap((e) =>
    e.name !== null && e.name !== props.environment.name ? [e.name] : [],
  ),
);
/** Nothing is asked of an environment that does not answer. */
const blocked = computed(() =>
  props.environment.status === "ok" ? undefined : envSettingsText.notAnswering(props.environment.name),
);

const loadTitle = computed(() => {
  if (dev.value && !runner.value) return text.workspacesLabel;
  if (runner.value && !dev.value) return text.runs;
  return text.cards.load;
});
const runsCard = computed(() => (runner.value && !dev.value ? detailText.clients : text.cards.runs));
/** How many of the runs in the queue each environment sent. */
const queuedFrom = (name: string) =>
  runs.value?.items.filter((r) => r.state === "waiting" && r.source === name).length ?? null;
const access = computed(() => (props.environment.name === "local" ? text.accessLocal : text.accessSsh));

const removal = computed(() => {
  const { name, workspaces, repositories } = props.environment;
  const items = [
    detailText.goneWorkspaces(workspaces?.length ?? null),
    detailText.goneWorktrees(worktrees.value?.items.filter((t) => !t.main).length ?? null),
    detailText.goneProjects(repositories?.length ?? null),
  ];
  const pending = props.tasks.filter(
    (t) => t.orchestrator === name && (t.task.state === "running" || t.task.state === "waiting"),
  ).length;
  if (pending) items.push(detailText.goneTasks(pending));
  return {
    title: text.removeEnvironmentTitle(name),
    detail: text.removeEnvironmentDetail,
    list: { heading: detailText.gone, items },
    typed: { label: detailText.typeToConfirm(name), name },
  };
});
const rows = computed(() =>
  (props.environment.workspaces ?? []).map((workspace) => ({
    environment: props.environment.name,
    stale: props.environment.status !== "ok",
    workspace,
    worktree: worktrees.value?.items.find((t) => t.workspace === workspace.slug),
    readAt: worktrees.value?.observed_at,
  })),
);
type Part = "workspaces" | "repositories" | "queue";
/** Each tab with how many it holds, when that is known. */
const tabs = computed<Tab<Part>[]>(() => [
  ...(dev.value
    ? ([
        { value: "workspaces", label: text.tabs.workspaces, count: props.environment.workspaces?.length },
        { value: "repositories", label: text.tabs.repositories, count: props.environment.repositories?.length },
      ] as const)
    : []),
  ...(runner.value
    ? ([{ value: "queue", label: text.tabs.queue, count: runs.value?.items.filter((r) => r.state === "waiting" || r.state === "running").length }] as const)
    : []),
]);
const chosen = ref(props.part);
/** The tab of the address, or the first one: its role may come later, or go. */
const shown = computed({
  get: () => (tabs.value.find((one) => one.value === chosen.value) ?? tabs.value[0]!).value,
  set: (to) => (chosen.value = to),
});
</script>

<template>
  <PageHeader>
    <template #state><StatusBadge :status="environment.status" /></template>
    <template #subtitle>
      {{ access }}
      <template v-if="info?.os"> · {{ info.os }}</template>
    </template>
    <template #actions>
      <ActionButton
        :label="text.runChecks"
        :done="text.checked"
        :action="() => client.checkEnvironment(environment.name)"
      />
      <ActionButton
        :label="text.removeEnvironment"
        :done="text.environmentRemoved(environment.name)"
        :confirm="removal"
        tone="danger"
        :blocked="environment.name === 'local' ? text.cannotRemoveLocal : undefined"
        :action="remove"
      />
    </template>
  </PageHeader>
  <!-- An unreachable or incompatible environment says why in the banner above. -->
  <BaseBanner v-if="absent" severity="info">
    <p>{{ environmentReason(environment) }}</p>
    <ErrorHelp :code="environment.code ?? null" />
  </BaseBanner>
  <p v-else-if="environment.reason && environment.status !== 'stale' && environment.status !== 'incompatible'" >
    <span class="reason">{{ environmentReason(environment) }}</span>&#32;
    <TechnicalDetail :words="environment.reason" />
  </p>
  <p v-if="environment.status !== 'ok' && environment.last_contact" class="detail">
    {{ text.lastKnown }}
    <time :datetime="environment.last_contact">{{ dateTime(environment.last_contact) }}</time>
  </p>

  <!-- Without its spillway-env, it has nothing to say of the rest. -->
  <div v-if="!absent" class="cards detail-cards">
    <BaseCard class="wide" aria-labelledby="card-resources">
      <div class="card-head">
        <h2 id="card-resources">{{ text.cards.resources }}</h2>
        <a :href="href('configuration', 'alerts')">{{ detailText.thresholdsLink }}</a>
      </div>
      <div class="resources">
        <ResourceMeasures :client="client" :environment="environment" large />
      </div>
    </BaseCard>

    <BaseCard class="load" aria-labelledby="card-load">
      <div class="card-head">
        <h2 id="card-load">{{ loadTitle }}</h2>
        <a :href="href('configuration', 'limits')">{{ detailText.limitsLink }}</a>
      </div>
      <template v-if="dev && info && environment.workspaces">
        <p v-if="runner" class="detail">{{ text.workspacesLabel }}</p>
        <p class="big">
          <span class="mono">{{ environment.workspaces.length }} / {{ info.limits.max_workspaces }}</span>
          <span v-if="environment.workspaces.length >= info.limits.max_workspaces" class="full"> {{ detailText.full }}</span>
        </p>
        <LoadGauge
          bare
          :label="text.workspacesLabel"
          :used="environment.workspaces.length"
          :limit="info.limits.max_workspaces"
          :description="text.workspacesGauge(environment.workspaces.length, info.limits.max_workspaces)"
        />
        <p class="detail">
          {{ detailText.workspacesAreAgents }}<template v-if="info.limits.ceiling !== null"> · {{ detailText.ceiling(info.limits.ceiling) }}</template>
        </p>
      </template>
      <template v-if="runner && running !== null && info?.limits.max_runs">
        <p v-if="dev" class="detail">{{ text.runs }}</p>
        <p class="big">
          <span class="mono">{{ running }} / {{ info.limits.max_runs }}</span>
          <span v-if="running >= info.limits.max_runs" class="full"> {{ detailText.full }}</span>
        </p>
        <LoadGauge
          bare
          :label="text.runs"
          :used="running"
          :limit="info.limits.max_runs"
          :description="text.runsGauge(running, info.limits.max_runs)"
        />
        <p class="detail">
          {{ detailText.runsNow }} · {{ detailText.waitingRuns(waiting ?? 0) }}<template v-if="info.limits.runs_ceiling !== null"> · {{ detailText.ceiling(info.limits.runs_ceiling) }}</template>
        </p>
      </template>
      <p v-if="!info || (dev && !environment.workspaces)" class="detail">{{ text.noLoad }}</p>
    </BaseCard>

    <BaseCard aria-labelledby="card-roles">
      <div class="card-head">
        <h2 id="card-roles">{{ text.cards.roles }}</h2>
        <RolesDialog
          v-if="info?.roles"
          :client="client"
          :environment="environment"
          :blocked="blocked"
          :queue="runs?.observed_at === null ? runs.items : null"
          :senders="senders"
          :orchestrator="orchestrators.find((o) => o.environment === environment.name)"
        />
      </div>
      <template v-if="info?.roles">
        <RolePills :roles="info.roles" />
        <ul class="role-help">
          <li v-for="name in info.roles" :key="name">{{ roleHelp[name] }}</li>
        </ul>
      </template>
      <p v-else class="detail">{{ text.noRole }}</p>
    </BaseCard>

    <BaseCard v-if="info" aria-labelledby="card-runs">
      <div class="card-head">
        <h2 id="card-runs">{{ runsCard }}</h2>
        <RunnerDialog
          v-if="dev"
          :client="client"
          :environments="environments"
          :environment="environment"
          :blocked="blocked"
        />
      </div>
      <dl v-if="dev">
        <dt>{{ text.sendsTo }}</dt>
        <dd>
          <a v-if="info.runner" :href="href('environments', info.runner)">{{ info.runner }}</a>
          <template v-else>{{ text.runsHere }}</template>
        </dd>
      </dl>
      <template v-if="runner">
        <p class="detail">{{ text.mayReceive }}</p>
        <ul v-if="feeders(environments, environment.name).length" class="feeders">
          <li v-for="other in feeders(environments, environment.name)" :key="other.name ?? ''">
            <a :href="href('environments', other.name!)">{{ other.name }}</a>
            <StatePill :status="other.status">{{ environmentStatus[other.status] }}</StatePill>
            <span v-if="queuedFrom(other.name!) !== null" class="detail">{{ detailText.queued(queuedFrom(other.name!)!) }}</span>
          </li>
        </ul>
        <p v-else class="detail">{{ text.nobody }}</p>
      </template>
    </BaseCard>

    <BaseCard aria-labelledby="card-version">
      <h2 id="card-version">{{ text.cards.version }}</h2>
      <p class="mono">{{ environment.version ?? text.unknown }}</p>
      <dl v-if="info">
        <template v-if="info.auto_update">
          <dt>{{ text.autoUpdate }}</dt>
          <dd>{{ autoUpdate[info.auto_update] }}</dd>
        </template>
        <template v-if="info.update">
          <dt>{{ text.update }}</dt>
          <dd>{{ info.update.version }} : {{ updateState[info.update.state] }}</dd>
        </template>
      </dl>
      <p v-for="warning in info?.warnings ?? []" :key="warning.code" class="reason">{{ warningText[warning.code] ?? warning.message }}</p>
    </BaseCard>

    <IdentityCard :client="client" :environment="environment" :blocked="blocked" />

    <BaseCard aria-labelledby="card-checks">
      <h2 id="card-checks">{{ text.cards.checks }}</h2>
      <ul v-if="environment.checks" class="checks">
        <li v-for="check in environment.checks" :key="check.id">
          <StatePill :severity="check.ok ? 'ok' : 'danger'">{{ check.ok ? text.checkOk : text.checkFailed }}</StatePill>
          <strong>{{ checkName[check.id] }}</strong>{{ " " }}
          <span v-if="!check.ok">{{ checkFailure[check.id] }}</span>
          <span class="detail"><code lang="en">{{ check.message }}</code></span>
        </li>
      </ul>
      <p v-else class="detail">{{ text.noChecks }}</p>
    </BaseCard>

    <BaseCard aria-labelledby="card-connection">
      <h2 id="card-connection">{{ text.cards.connection }}</h2>
      <dl>
        <template v-if="environment.address">
          <dt>{{ text.address }}</dt>
          <dd class="mono">{{ environment.address }}</dd>
        </template>
        <template v-if="environment.fingerprint">
          <dt>{{ text.fingerprint }}</dt>
          <dd class="mono">{{ environment.fingerprint }}</dd>
        </template>
        <dt>{{ text.lastContact }}</dt>
        <dd>{{ environment.last_contact ? dateTime(environment.last_contact) : text.never }}</dd>
        <template v-if="info">
          <dt>{{ text.system }}</dt>
          <dd>{{ info.os ?? text.unknown }}</dd>
          <dt>{{ text.engine }}</dt>
          <dd>{{ info.engine ?? text.unknown }}</dd>
          <dt>{{ text.domain }}</dt>
          <dd class="mono">{{ info.domain }}</dd>
          <dt>{{ text.scheme }}</dt>
          <dd class="mono">{{ info.url_scheme }}</dd>
        </template>
      </dl>
    </BaseCard>
  </div>

  <TrustedRepositories v-if="dev" :key="environment.name" :client="client" :environment="environment" :tasks="tasks" />

  <TabGroup v-if="tabs.length && !absent" v-model="shown" :label="text.tabsLabel(environment.name)" :tabs="tabs">
    <template #workspaces>
      <div class="merged"><RemoveMerged :client="client" :rows="rows" /></div>
      <p v-if="environment.workspaces === null" class="detail">{{ text.unknownWorkspaces }}</p>
      <EmptyState v-else-if="environment.workspaces.length === 0" :title="emptyText.workspaces.title">
        {{ emptyText.workspaces.why }}
      </EmptyState>
      <WorkspaceTable
        v-else
        :client="client"
        :caption="text.caption(environment.name)"
        :rows="rows"
      />
      <Leftovers
        v-if="leftovers.worktrees.length || leftovers.routes.length"
        :client="client"
        :worktrees="leftovers.worktrees"
        :routes="leftovers.routes"
        :unchecked="leftovers.unchecked"
        :answering="answering"
        :removing="removeAndList"
      />
      <p v-else-if="leftovers.unchecked.length" class="detail">{{ text.leftoversNotRead }}</p>
    </template>
    <template #repositories>
      <p v-if="environment.repositories === null" class="detail">{{ text.unknownRepositories }}</p>
      <EmptyState v-else-if="environment.repositories.length === 0" :title="emptyText.repositories.title">
        {{ emptyText.repositories.why }}
        <template #actions>
          <a class="btn" :href="href('projects')">{{ rulesText.toProjects }}</a>
        </template>
      </EmptyState>
      <RepositoryTable
        v-else
        :client="client"
        :environment="environment.name"
        :repositories="environment.repositories"
        :reachable="environment.status === 'ok'"
      />
    </template>
    <template #queue>
      <p v-if="runs === null" class="detail">{{ text.queueUnknown }}</p>
      <p v-else-if="runs === undefined" role="status">{{ text.loading }}</p>
      <template v-else>
        <p v-if="runs.observed_at" class="detail stale">{{ text.readOn(dateTime(runs.observed_at)) }}</p>
        <EmptyState v-if="runs.items.length === 0" :title="emptyText.runs.title">
          {{ emptyText.runs.why }}
        </EmptyState>
        <RunTable v-else :environment="environment.name" :runs="runs.items" />
      </template>
    </template>
  </TabGroup>
</template>

<style scoped>
.merged {
  display: flex;
  flex-wrap: wrap;
  justify-content: flex-end;
}

.merged:has(*) {
  margin-top: 8px;
}
</style>
