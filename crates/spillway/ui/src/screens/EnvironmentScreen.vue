<script setup lang="ts">
import PageHeader from "../components/PageHeader.vue";
import { TabsContent, TabsList, TabsRoot, TabsTrigger } from "reka-ui";
import { computed, nextTick } from "vue";

import ActionButton from "../components/ActionButton.vue";
import LoadGauge from "../components/LoadGauge.vue";
import RepositoryTable from "../components/RepositoryTable.vue";
import ResourceMeasures from "../components/ResourceMeasures.vue";
import RunTable from "../components/RunTable.vue";
import RolePills from "../components/RolePills.vue";
import StatusBadge from "../components/StatusBadge.vue";
import WorkspaceTable from "../components/WorkspaceTable.vue";
import type { DataClient } from "../data/client";
import type { EnvironmentSnapshot } from "../data/types";
import { dateTime } from "../format";
import { useLoad } from "../load";
import { feeders, hasRole } from "../model";
import { href } from "../route";
import { autoUpdate, checkName, text, updateState } from "../strings";

const props = defineProps<{
  client: DataClient;
  environments: EnvironmentSnapshot[];
  environment: EnvironmentSnapshot & { name: string };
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
const worktrees = useLoad(async () =>
  dev.value ? props.client.listWorktrees(props.environment.name) : { items: [], observed_at: null },
);
const rows = computed(() =>
  (props.environment.workspaces ?? []).map((workspace) => ({
    environment: props.environment.name,
    stale: props.environment.status !== "ok",
    workspace,
    worktree: worktrees.value?.items.find((t) => t.workspace === workspace.slug),
    readAt: worktrees.value?.observed_at,
  })),
);
const tabs = computed(() => [
  ...(dev.value ? (["workspaces", "repositories"] as const) : []),
  ...(runner.value ? (["queue"] as const) : []),
]);
</script>

<template>
  <PageHeader>
    <template #state><StatusBadge :status="environment.status" /></template>
    <template #subtitle>
      {{ environment.name === "local" ? text.local : environment.address }}
      <template v-if="info?.os"> · {{ info.os }}</template>
    </template>
    <template #actions>
      <ActionButton
        v-if="environment.status === 'ok'"
        :label="text.runChecks"
        :done="text.checked"
        :action="() => client.checkEnvironment(environment.name)"
      />
      <ActionButton
        :label="text.removeEnvironment"
        :done="text.environmentRemoved(environment.name)"
        :confirm="{ title: text.removeEnvironmentTitle(environment.name), detail: text.removeEnvironmentDetail }"
        hold
        :blocked="environment.name === 'local' ? text.cannotRemoveLocal : undefined"
        :action="remove"
      />
    </template>
  </PageHeader>
  <!-- An unreachable or incompatible environment says why in the banner above. -->
  <p v-if="environment.reason && environment.status !== 'stale' && environment.status !== 'incompatible'" class="reason">{{ environment.reason }}</p>
  <p v-if="environment.status !== 'ok' && environment.last_contact" class="detail">
    {{ text.lastKnown }}
    <time :datetime="environment.last_contact">{{ dateTime(environment.last_contact) }}</time>
  </p>

  <div class="cards detail-cards">
    <section class="card wide" aria-labelledby="card-resources">
      <h2 id="card-resources">{{ text.cards.resources }}</h2>
      <ResourceMeasures :client="client" :environment="environment" />
    </section>

    <section class="card" aria-labelledby="card-load">
      <h2 id="card-load">{{ text.cards.load }}</h2>
      <LoadGauge
        v-if="dev && info && environment.workspaces"
        :label="text.workspacesLabel"
        :used="environment.workspaces.length"
        :limit="info.limits.max_workspaces"
        :description="text.workspacesGauge(environment.workspaces.length, info.limits.max_workspaces)"
      />
      <LoadGauge
        v-if="runner && running !== null && info?.limits.max_runs"
        :label="text.runs"
        :used="running"
        :limit="info.limits.max_runs"
        :description="text.runsGauge(running, info.limits.max_runs)"
      />
      <p v-if="!info || (dev && !environment.workspaces)" class="detail">{{ text.noLoad }}</p>
      <p><a :href="href('configuration', 'limits')">{{ text.editLimits }}</a></p>
    </section>

    <section class="card" aria-labelledby="card-roles">
      <h2 id="card-roles">{{ text.cards.roles }}</h2>
      <RolePills v-if="info?.roles" :roles="info.roles" />
      <p v-else class="detail">{{ text.noRole }}</p>
    </section>

    <section v-if="info" class="card" aria-labelledby="card-runs">
      <h2 id="card-runs">{{ text.cards.runs }}</h2>
      <dl v-if="dev">
        <dt>{{ text.sendsTo }}</dt>
        <dd>
          <a v-if="info.runner" :href="href('environments', info.runner)">{{ info.runner }}</a>
          <template v-else>{{ text.runsHere }}</template>
        </dd>
      </dl>
      <template v-if="runner">
        <p class="detail">{{ text.mayReceive }}</p>
        <ul v-if="feeders(environments, environment.name).length">
          <li v-for="other in feeders(environments, environment.name)" :key="other.name ?? ''">
            <a :href="href('environments', other.name!)">{{ other.name }}</a>
          </li>
        </ul>
        <p v-else class="detail">{{ text.nobody }}</p>
      </template>
    </section>

    <section class="card" aria-labelledby="card-version">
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
      <p v-for="warning in info?.warnings ?? []" :key="warning.code" class="reason">{{ warning.message }}</p>
    </section>

    <section class="card" aria-labelledby="card-checks">
      <h2 id="card-checks">{{ text.cards.checks }}</h2>
      <ul v-if="environment.checks" class="checks">
        <li v-for="check in environment.checks" :key="check.id">
          <span class="badge" :data-severity="check.ok ? 'ok' : 'warning'">{{ check.ok ? text.checkOk : text.checkFailed }}</span>
          <strong>{{ checkName[check.id] }}</strong>
          <span class="detail">{{ check.message }}</span>
        </li>
      </ul>
      <p v-else class="detail">{{ text.noChecks }}</p>
    </section>

    <section class="card" aria-labelledby="card-connection">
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
    </section>
  </div>

  <TabsRoot v-if="tabs.length" :default-value="tabs[0]" activation-mode="automatic">
    <TabsList class="tabs" :aria-label="text.tabsLabel(environment.name)">
      <TabsTrigger v-for="tab in tabs" :key="tab" :value="tab">{{ text.tabs[tab] }}</TabsTrigger>
    </TabsList>
    <TabsContent v-if="dev" value="workspaces">
      <p v-if="environment.workspaces === null" class="detail">{{ text.unknownWorkspaces }}</p>
      <p v-else-if="environment.workspaces.length === 0" class="detail">{{ text.noWorkspace }}</p>
      <WorkspaceTable
        v-else
        :client="client"
        :caption="text.caption(environment.name)"
        :rows="rows"
      />
    </TabsContent>
    <TabsContent v-if="dev" value="repositories">
      <p v-if="environment.repositories === null" class="detail">{{ text.unknownRepositories }}</p>
      <p v-else-if="environment.repositories.length === 0" class="detail">{{ text.noRepository }}</p>
      <RepositoryTable
        v-else
        :client="client"
        :environment="environment.name"
        :repositories="environment.repositories"
        :reachable="environment.status === 'ok'"
      />
    </TabsContent>
    <TabsContent v-if="runner" value="queue">
      <p v-if="runs === null" class="detail">{{ text.queueUnknown }}</p>
      <p v-else-if="runs === undefined" role="status">{{ text.loading }}</p>
      <template v-else>
        <p v-if="runs.observed_at" class="detail stale">{{ text.readOn(dateTime(runs.observed_at)) }}</p>
        <p v-if="runs.items.length === 0" class="detail">{{ text.noRun }}</p>
        <RunTable v-else :environment="environment.name" :runs="runs.items" />
      </template>
    </TabsContent>
  </TabsRoot>
</template>
