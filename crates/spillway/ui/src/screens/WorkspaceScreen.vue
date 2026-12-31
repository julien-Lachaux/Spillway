<script setup lang="ts">
import BaseBanner from "../components/BaseBanner.vue";
import BaseCard from "../components/BaseCard.vue";
import DataTable from "../components/DataTable.vue";
import FormField from "../components/FormField.vue";
import PageHeader from "../components/PageHeader.vue";

import ActionButton from "../components/ActionButton.vue";
import AddressLink from "../components/AddressLink.vue";
import BranchLink from "../components/BranchLink.vue";
import WorkspacePullRequest from "../components/WorkspacePullRequest.vue";
import OpenButton from "../components/OpenButton.vue";
import RestartButton from "../components/RestartButton.vue";
import RouteProbe from "../components/RouteProbe.vue";
import SelectBox from "../components/SelectBox.vue";
import StartSteps from "../components/StartSteps.vue";
import StatePill from "../components/StatePill.vue";
import TabGroup from "../components/TabGroup.vue";
import WorkspaceRuns from "../components/WorkspaceRuns.vue";
import TechnicalDetail from "../components/TechnicalDetail.vue";
import WorkStatus from "../components/WorkStatus.vue";
import type { DataClient } from "../data/client";
import type { Collected, EnvironmentSnapshot, TrackedTask, Workspace } from "../data/types";
import { computed, ref } from "vue";
import { environmentReason, workspaceReason } from "../failure";
import { dateTime } from "../format";
import { useGithub } from "../github";
import { useLoad } from "../load";
import { atWork, executionEnvironment } from "../model";
import { href } from "../route";
import { useRemoval, useWaiting } from "../approvals";
import { approvalText, containerStateText, text, workspaceState, workspaceText } from "../strings";
import { webLink } from "../url";

const props = defineProps<{
  client: DataClient;
  environment: EnvironmentSnapshot & { name: string };
  workspace: Workspace;
  environments: EnvironmentSnapshot[];
  tasks: Collected<TrackedTask>;
  /** `logs`: opened on the logs, as a workspace that failed is. */
  part: string | null;
}>();

const removal = useRemoval();
const github = useGithub();
const waitingFor = useWaiting();
/** Its commands that will not be launched. */
const waiting = computed(() => waitingFor(props.environment.name, props.workspace.slug));
/** The task at work in it first: one that is over may have left it to another. */
const linked = computed(() => {
  const all = props.tasks.items.filter(
    (t) =>
      t.task.workspace === props.workspace.slug &&
      executionEnvironment(t) === props.environment.name,
  );
  return all.find(atWork) ?? all[0];
});
const shown = ref<"information" | "logs">(props.part === "logs" || props.workspace.state === "failed" ? "logs" : "information");

// Computed, so that reading the environments again does not ask for all of these again.
const on = computed(() => props.environment.name);
const slug = computed(() => props.workspace.slug);
/** Containers and logs are read again once a start is over. */
const starting = computed(() => props.workspace.state === "starting");
const containers = useLoad(() => (starting.value, props.client.containers(on.value, slug.value)));
/** Unknown: the three steps are shown, as for most projects. */
const hasUp = computed(
  () =>
    props.environment.repositories?.find((r) => r.project === props.workspace.project)
      ?.has_up_command !== false,
);
const host = computed(() => {
  const url = props.workspace.url;
  return url && webLink(url) && URL.canParse(url) ? new URL(url).hostname : null;
});
const logs = useLoad(() => (starting.value, props.client.logs(on.value, slug.value)));
const worktrees = useLoad(() => (starting.value, props.client.listWorktrees(on.value)));
const worktree = computed(() => worktrees.value?.items.find((t) => t.workspace === props.workspace.slug));
const creator = computed(() =>
  props.workspace.created_by === "operator" ? text.byOperator : text.byAgent(props.workspace.created_by),
);
const source = ref("");
const sources = computed(() => [...new Set((logs.value ?? []).map((l) => l.container))].sort());
const lines = computed(() =>
  (logs.value ?? []).filter((l) => source.value === "" || l.container === source.value),
);
</script>

<template>
  <PageHeader>
    <template #state><StatePill :state="workspace.state">{{ workspaceState[workspace.state] }}</StatePill></template>
    <template #subtitle>{{ text.projectOn(workspace.project, environment.name) }}</template>
    <template v-if="environment.status === 'ok'" #actions>
      <OpenButton
        class="workspace-open"
        :main="workspace.state === 'running'"
        :client="client"
        :environment="environment.name"
        :workspace="workspace"
        :wording="{ label: workspaceText.openUrl, name: workspaceText.openUrlName(workspace.slug) }"
      />
      <RestartButton :client="client" :environment="environment.name" :workspace="workspace" />
      <ActionButton
        :label="workspaceText.remove"
        :name="text.removeWorkspace"
        :done="text.removed(workspace.slug)"
        :confirm="removal(environment.name, workspace.slug)"
        tone="danger"
        :action="() => client.workspaceDown(environment.name, workspace.slug)"
      />
    </template>
  </PageHeader>
  <p v-if="environment.status === 'error' || environment.status === 'unconfirmed'" class="reason">{{ environmentReason(environment) }}</p>
  <BaseBanner v-if="waiting.length" split severity="warning">
    <p><strong>{{ approvalText.waitingTitle(waiting.join(", ")) }}</strong> {{ approvalText.waitingDetail }}</p>
    <a class="btn" :href="href('approvals')">{{ approvalText.review }}</a>
  </BaseBanner>
  <BaseBanner v-if="workspace.state === 'failed'">
    <p><strong>{{ text.failedTitle }}</strong></p>
    <template v-if="workspace.error">
      <p>{{ workspaceReason(workspace.error.code) }}</p>
      <p><TechnicalDetail :words="workspace.error.message" /></p>
    </template>
    <p class="detail">{{ text.failedWhatNext }}</p>
  </BaseBanner>
  <template v-else-if="workspace.error">
    <p class="reason">{{ workspaceReason(workspace.error.code) }}</p>
    <p><TechnicalDetail :words="workspace.error.message" /></p>
  </template>
  <StartSteps :workspace="workspace" :has-up="hasUp" />
  <WorkspacePullRequest
    v-if="environment.status === 'ok'"
    :key="`${environment.name}/${workspace.slug}`"
    :client="client"
    :environment="environment.name"
    :workspace="workspace"
    :task="linked && atWork(linked) ? linked : null"
    :unread="tasks.missing"
  />
  <TabGroup
    v-model="shown"
    :label="text.tabsLabel(workspace.slug)"
    :tabs="[
      { value: 'information', label: text.information },
      { value: 'logs', label: text.logs },
    ]"
  >
    <template #information>
    <BaseCard as="div" class="kv">
      <dl>
        <dt>{{ text.project }}</dt>
        <dd><a :href="href('projects', workspace.project)">{{ workspace.project }}</a></dd>
        <dt>{{ text.branch }}</dt>
        <dd>
          <BranchLink :branch="workspace.branch" v-bind="github.branch(environment.name, workspace.project, workspace.slug)" />
        </dd>
        <dt>{{ text.environmentColumn }}</dt>
        <dd><a :href="href('environments', environment.name)">{{ environment.name }}</a></dd>
        <dt>{{ text.state }}</dt>
        <dd><StatePill :state="workspace.state">{{ workspaceState[workspace.state] }}</StatePill></dd>
        <dt>{{ text.url }}</dt>
        <dd>
          <span v-if="workspace.url === null">{{ text.noUrl }}</span>
          <AddressLink v-else :url="workspace.url" />
        </dd>
        <template v-if="environment.status === 'ok' && host">
          <dt>{{ text.urlAnswer }}</dt>
          <dd><RouteProbe :client="client" :environment="environment.name" :host="host" /></dd>
        </template>
        <dt>{{ text.worktree }}</dt>
        <dd class="workspace-worktree">
          <span class="mono">{{ workspace.worktree }}</span>
          <template v-if="worktree">
            <WorkStatus :worktree="worktree" />
            <span v-if="worktrees?.observed_at" class="detail stale">{{ text.readOn(dateTime(worktrees.observed_at)) }}</span>
          </template>
        </dd>
        <dt>{{ text.created }}</dt>
        <dd>{{ workspaceText.createdBy(dateTime(workspace.created_at), creator) }}</dd>
        <dt>{{ text.linkedTask }}</dt>
        <dd>
          <a v-if="linked" :href="href('tasks', `${linked.orchestrator}/${linked.task.id}`)">{{ linked.task.title }}</a>
          <template v-else-if="tasks.missing.length">{{ text.linkedTaskUnknown(tasks.missing.join(", ")) }}</template>
          <template v-else>{{ text.noLinkedTask }}</template>
        </dd>
      </dl>
    </BaseCard>

    <section aria-labelledby="workspace-containers">
      <h2 id="workspace-containers">{{ text.containersTitle }}</h2>
      <p v-if="containers === undefined" role="status">{{ text.loading }}</p>
      <p v-else-if="containers === null" class="detail">{{ text.containersUnknown }}</p>
      <p v-else-if="containers.length === 0" class="detail">{{ text.noContainer }}</p>
      <DataTable v-else :caption="text.containersTitle + ' de ' + workspace.slug" :columns="text.containerColumns">
        <tr v-for="container in containers" :key="container.name">
          <th scope="row">{{ container.name }}</th>
          <td><StatePill :state="container.state === 'running' ? 'running' : 'stopped'">{{ containerStateText(container.state) }}</StatePill></td>
          <td>{{ container.cpu_percent === null ? "—" : `${container.cpu_percent} %` }}</td>
          <td>
            {{ container.mem_bytes === null ? "—" : text.megabytes(container.mem_bytes) }}
            <template v-if="container.mem_limit_bytes !== null">/ {{ text.megabytes(container.mem_limit_bytes) }}</template>
          </td>
          <td>{{ container.pids ?? "—" }}</td>
          <td>
            {{ container.limits ? text.containerLimits(container.limits.cpus, container.limits.memory, container.limits.pids, container.limits.origin) : "—" }}
          </td>
        </tr>
      </DataTable>
    </section>

    <WorkspaceRuns :client="client" :environments="environments" :slug="workspace.slug" />
    </template>
    <template #logs>
    <section aria-labelledby="workspace-logs">
      <h2 id="workspace-logs">{{ text.logs }}</h2>
      <p v-if="logs === undefined" role="status">{{ text.loading }}</p>
      <p v-else-if="logs === null" class="detail">{{ text.logsUnknown }}</p>
      <p v-else-if="logs.length === 0" class="detail">{{ text.noLog }}</p>
      <!-- Output of the project's containers: plain text only, never markup. -->
      <template v-else>
        <p class="log-filter">
          <FormField :label="text.logSource" v-slot="field">
            <SelectBox
              v-bind="field"
              v-model="source"
              :options="[{ value: '', label: text.allSources }, ...sources.map((name) => ({ value: name, label: name }))]"
            />
          </FormField>
          <span class="detail">{{ workspaceText.lastLines }}</span>
        </p>
        <pre class="log" role="log" tabindex="0" :aria-label="text.logsLabel"><template v-for="(line, index) in lines" :key="index">{{ line.time }} {{ line.container }} {{ line.text + "\n" }}</template></pre>
      </template>
    </section>
    </template>
  </TabGroup>
</template>
