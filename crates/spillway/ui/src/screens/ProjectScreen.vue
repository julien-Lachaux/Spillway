<script setup lang="ts">
import BaseBanner from "../components/BaseBanner.vue";
import BaseButton from "../components/BaseButton.vue";
import BaseCard from "../components/BaseCard.vue";
import DataTable from "../components/DataTable.vue";
import EmptyState from "../components/EmptyState.vue";
import PageHeader from "../components/PageHeader.vue";
import { computed, useTemplateRef } from "vue";

import AgentMode from "../components/AgentMode.vue";
import AgentTable from "../components/AgentTable.vue";
import DefinitionNote from "../components/DefinitionNote.vue";
import GithubRules from "../components/GithubRules.vue";
import KeyCheck from "../components/KeyCheck.vue";
import RegroupProject from "../components/RegroupProject.vue";
import RequiredReviews from "../components/RequiredReviews.vue";
import RemoveMerged from "../components/RemoveMerged.vue";
import ProjectTrust from "../components/ProjectTrust.vue";
import TaskReadiness from "../components/TaskReadiness.vue";
import TrustButton from "../components/TrustButton.vue";
import RepositorySetup from "../components/RepositorySetup.vue";
import StatePill from "../components/StatePill.vue";
import WorkspaceTable from "../components/WorkspaceTable.vue";
import { dateTime } from "../format";
import type { DataClient } from "../data/client";
import type { Collected, Configuration, EnvironmentSnapshot, Orchestrator, ProjectRules } from "../data/types";
import { agentHref, atLeast, commandText, managedName, rulesOf, unread, type Project } from "../model";
import { useLoad } from "../load";
import { repositoriesOf, useRepository } from "../repository";
import { href } from "../route";
import { agentModeText, agentName, emptyText, orchestratorText, projectText, rulesText, ruleTrigger, text, trustText } from "../strings";
import { identityOf, placesOf, refusedAt } from "../trust";

const props = defineProps<{
  client: DataClient;
  project: Project;
  environments: EnvironmentSnapshot[];
  /** `null`: they could not be read. */
  orchestrators: Orchestrator[] | null;
  rules: Collected<ProjectRules> | null;
  /** What a link asked for on this page. */
  part: string | null;
  /** `null` until it is read. */
  configuration: Configuration | null;
  /** Every known group. */
  groups: string[];
}>();
/** GitHub was read: what needs attention may have changed. */
const emit = defineEmits<{ read: [] }>();

const distinct = (values: (string | null)[]) => [...new Set(values.filter((v) => v !== null))].join(", ");
const repositories = computed(() => props.project.clones.map((c) => c.repository));
/** `owner/repo` of the clones on GitHub. */
const onGithub = computed(() => repositoriesOf(props.project));
const repository = computed(() => onGithub.value[0] ?? null);
const reader = useRepository(props.client, () => props.project, () => repository.value, () => emit("read"));
const { settings, keys } = reader;

// Every clone has the same base branch: the first that answers is asked.
const clone = computed(() => props.project.clones.find((c) => c.environment.status === "ok") ?? null);
const from = computed(() => clone.value && `${clone.value.environment.name}\n${clone.value.repository.project}`);
const agents = useLoad(async () => {
  if (from.value === null) return null;
  const [environment, name] = from.value.split("\n");
  return props.client.projectAgents(environment!, name!);
});
const mode = computed(() => agents.value?.mode ?? null);
const agentMode = useTemplateRef<InstanceType<typeof AgentMode>>("agentMode");
const places = computed(() => placesOf(props.project));
const refused = computed(() => refusedAt(places.value, mode.value));
const commands = computed(() => {
  const up = repositories.value.map((r) => r.has_up_command);
  if (up.length === 0) return null;
  if (up.every(Boolean)) return "declared" as const;
  return up.some(Boolean) ? ("declaredSome" as const) : ("notDeclared" as const);
});
const minimums = computed(() => [...new Set(repositories.value.flatMap((r) => r.min_version ?? []))]);
/** `null`: nothing to compare, or not comparable. */
const version = computed(() => props.configuration?.version ?? null);
const satisfied = computed(() => {
  if (!version.value || minimums.value.length === 0) return null;
  const results = minimums.value.map((minimum) => atLeast(version.value!, minimum));
  if (results.includes(false)) return false;
  return results.includes(null) ? null : true;
});
const place = computed(() => {
  if (props.orchestrators === null) return text.unknown;
  const found = props.orchestrators.find((o) => managedName(o, props.project.id));
  if (!found) return projectText.noOrchestrator;
  if (found.stopped.includes(managedName(found, props.project.id)!)) return orchestratorText.stopped;
  return found.environment === "local" ? text.workstation : text.serviceOn(found.environment);
});
/** `null`: not known. */
const rules = computed(() => rulesOf(props.rules?.items ?? [], props.project.id)?.rules ?? null);
/** Where a workspace of this project may be, unknown. */
const notRead = computed(() => unread(props.environments, "workspaces"));
const rows = computed(() =>
  props.project.workspaces.map(({ environment, workspace }) => ({
    environment: environment.name,
    stale: environment.status !== "ok",
    workspace,
  })),
);
</script>

<template>
  <PageHeader>
    <template #subtitle>
      {{ projectText.identifier }} <span class="mono">{{ project.id }}</span> ·
      {{ text.repository }} <span class="mono">{{ distinct(repositories.map((r) => r.remote)) || text.unknown }}</span>
    </template>
    <template #actions>
      <a
        v-for="name in onGithub"
        :key="name"
        class="btn primary"
        :href="href('new-project', name)"
        :aria-label="projectText.deployName(name)"
        >{{ projectText.deploy }}</a
      >
    </template>
  </PageHeader>
  <DefinitionNote v-for="repository in onGithub" :key="repository" :client="client" :repository="repository" />
  <BaseBanner v-if="refused.length" severity="danger">
    <p>
      <strong>{{ trustText.place.refusedTitle(refused.map((p) => p.environment.name)) }}</strong>
      {{ trustText.place.refusedDetail(distinct(refused.map((p) => identityOf(p.repository)))) }}
    </p>
    <p class="trust-actions">
      <TrustButton v-for="place in refused" :key="place.environment.name" :client="client" :place="place" :mode="mode" tone="primary" />
      <BaseButton @click="agentMode?.focus()">{{ trustText.changeMode }}</BaseButton>
    </p>
  </BaseBanner>
  <BaseBanner v-if="commands === 'notDeclared'" severity="info">
    <p><strong>{{ projectText.noCommandTitle }}</strong> {{ projectText.noCommandDetail }}</p>
  </BaseBanner>
  <TaskReadiness :client="client" :project="project" :orchestrators="orchestrators" :configuration="configuration" :mode="mode" here />
  <BaseCard as="div" class="summary">
    <dl>
      <dt>{{ text.group }}</dt>
      <dd>
        <a v-if="project.group" class="inline" :href="href('groups', project.group)">{{ project.group }}</a>
        <template v-else>{{ text.noGroup }}</template>
        {{ " " }}<RegroupProject :client="client" :project="project" :groups="groups" :orchestrators="orchestrators ?? []" />
      </dd>
      <template v-if="onGithub.length">
        <dt>{{ projectText.githubRepository }}</dt>
        <dd class="mono">{{ onGithub.join(", ") }}</dd>
        <dt>{{ projectText.visibility }}</dt>
        <dd>{{ settings ? projectText.visibilityOf(settings.private) : text.unknown }}</dd>
      </template>
      <dt>{{ text.defaultBranch }}</dt>
      <dd class="mono">{{ distinct(repositories.map((r) => r.default_branch)) || text.unknown }}</dd>
      <dt>{{ text.pinned }}</dt>
      <dd>
        <span class="mono">{{ minimums.join(", ") || text.noPin }}</span>
        {{ " " }}
        <StatePill v-if="satisfied !== null" :severity="satisfied ? 'ok' : 'warning'">
          {{ satisfied ? projectText.satisfied(version!) : projectText.unsatisfied(version!) }}
        </StatePill>
      </dd>
      <template v-if="commands">
        <dt>{{ projectText.commands }}</dt>
        <dd>
          <StatePill :severity="commands === 'declared' ? 'ok' : 'warning'">{{ projectText[commands] }}</StatePill>
        </dd>
      </template>
      <template v-if="places.length">
        <dt>{{ trustText.place.title }}</dt>
        <dd><ProjectTrust :client="client" :places="places" :mode="mode" /></dd>
      </template>
      <dt>{{ agentModeText.title }}</dt>
      <dd>
        <AgentMode ref="agentMode" :key="repository ?? ''" :client="client" :project="project.id" :repository="repository" :declared="mode" />
      </dd>
      <dt>{{ projectText.orchestrator }}</dt>
      <dd>
        {{ place }}
        <a class="inline" :href="href('orchestrator', 'projects')" :aria-label="projectText.manageName">{{ projectText.manage }}</a>
      </dd>
    </dl>
  </BaseCard>

  <section aria-labelledby="project-workspaces">
    <div class="section-head">
      <h2 id="project-workspaces">{{ text.sections.workspaces }}</h2>
      <RemoveMerged :client="client" :rows="rows" />
    </div>
    <p v-if="notRead.length" class="detail">{{ text.workspacesNotRead(notRead.join(", ")) }}</p>
    <WorkspaceTable v-if="rows.length" :client="client" :caption="text.caption(project.id)" :rows="rows" show-environment />
    <EmptyState v-else-if="!notRead.length" :title="emptyText.workspaces.title" :level="3">
      {{ emptyText.workspaces.why }}
    </EmptyState>
  </section>

  <template v-if="repository">
    <RepositorySetup :key="`setup ${repository}`" :client="client" :repository="repository" :reader="reader" />
    <GithubRules :key="`rules ${repository}`" :client="client" :repository="repository" :reader="reader" />
    <RequiredReviews v-if="settings?.definition === 'read'" :key="`reviews ${repository}`" :client="client" :repository="repository" />
  </template>

  <section aria-labelledby="project-clones">
    <h2 id="project-clones">{{ text.clones }}</h2>
    <EmptyState v-if="project.clones.length === 0" :title="emptyText.clones.title" :level="3">
      {{ emptyText.clones.why }}
    </EmptyState>
    <DataTable v-else :caption="text.clonesCaption" :columns="[...text.cloneColumns, text.keyColumn]">
      <tr v-for="{ environment, repository: cloned } in project.clones" :key="environment.name">
        <th scope="row">
          <a :href="href('environments', environment.name)">{{ environment.name }}</a>
          <span v-if="environment.status !== 'ok'" class="detail stale">{{ text.stale }}</span>
        </th>
        <td><code>{{ cloned.key.fingerprint ?? "—" }}</code></td>
        <td>{{ cloned.last_fetch ? dateTime(cloned.last_fetch) : text.never }}</td>
        <td>
          <KeyCheck v-if="environment.status === 'ok'" :client="client" :environment="environment.name" :repository="cloned" :known="keys.find((k) => k.environment === environment.name)?.state" />
          <span v-else class="detail">{{ text.noActionStale }}</span>
        </td>
      </tr>
    </DataTable>
  </section>

  <AgentTable :client="client" :repository="repository" :project="project" :read="agents" :reachable="clone !== null" :rules="rules ?? []" :part="part" />

  <section aria-labelledby="project-rules">
    <div class="section-head">
      <h2 id="project-rules">{{ text.sections.rules }}</h2>
      <a class="btn" :href="href('rules', project.id)">{{ rulesText.manage }}</a>
    </div>
    <p v-if="rules === null" class="detail">{{ rulesText.unknownTitle }}</p>
    <EmptyState v-else-if="rules.length === 0" :title="rulesText.none(project.id)" :level="3">
      {{ rulesText.noneDetail }}
    </EmptyState>
    <BaseCard v-else as="ul" class="rule-list" :aria-label="rulesText.caption(project.id)">
      <li v-for="rule in rules" :key="rule.name">
        <div>
          <strong>{{ rule.title }}</strong>
          <p class="detail">
            {{ ruleTrigger(rule.trigger) }} ·
            <a v-if="rule.action.kind === 'agent'" class="inline" :href="agentHref(project.id, rule.action.agent)">{{ agentName(rule.action.agent) }}</a>
            <code v-else>{{ commandText(rule.action.argv) }}</code>
            <StatePill v-if="rule.agent_active === false" severity="warning">{{ rulesText.agentOff }}</StatePill>
          </p>
        </div>
        <div class="chips">
          <span class="detail">{{ rulesText.roleShort[rule.role] }}</span>
          <span v-for="place in rule.environments" :key="place.name" class="chip mono">{{ rulesText.placeState(place.name, place.enabled) }}</span>
        </div>
      </li>
    </BaseCard>
  </section>
</template>
