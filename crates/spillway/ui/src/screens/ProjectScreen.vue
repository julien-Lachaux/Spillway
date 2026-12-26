<script setup lang="ts">
import PageHeader from "../components/PageHeader.vue";
import { computed } from "vue";

import AgentTable from "../components/AgentTable.vue";
import KeyCheck from "../components/KeyCheck.vue";
import WorkspaceTable from "../components/WorkspaceTable.vue";
import { dateTime } from "../format";
import type { DataClient } from "../data/client";
import type { Collected, Orchestrator, ProjectRules } from "../data/types";
import { agentHref, atLeast, commandText, isEnabled, rulesOf, type Project } from "../model";
import { href } from "../route";
import { agentName, orchestratorText, projectText, rulesText, ruleTrigger, text } from "../strings";

const props = defineProps<{
  client: DataClient;
  project: Project;
  /** `null`: they could not be read. */
  orchestrators: Orchestrator[] | null;
  rules: Collected<ProjectRules> | null;
  /** What a link asked for on this page. */
  part: string | null;
  /** The client's own version, once known. */
  version: string | null;
}>();

const distinct = (values: (string | null)[]) => [...new Set(values.filter((v) => v !== null))].join(", ");
const repositories = computed(() => props.project.clones.map((c) => c.repository));
/** `owner/repo` of the clones on GitHub. */
const onGithub = computed(() => [
  ...new Set(
    repositories.value.flatMap((r) => /^github\/([^/]+\/[^/]+)$/.exec(r.remote)?.[1] ?? []),
  ),
]);
const commands = computed(() => {
  const up = repositories.value.map((r) => r.has_up_command);
  if (up.length === 0) return null;
  if (up.every(Boolean)) return "declared" as const;
  return up.some(Boolean) ? ("declaredSome" as const) : ("notDeclared" as const);
});
const minimums = computed(() => [...new Set(repositories.value.flatMap((r) => r.min_version ?? []))]);
/** `null`: nothing to compare, or not comparable. */
const satisfied = computed(() => {
  if (!props.version || minimums.value.length === 0) return null;
  const results = minimums.value.map((minimum) => atLeast(props.version!, minimum));
  if (results.includes(false)) return false;
  return results.includes(null) ? null : true;
});
const place = computed(() => {
  if (props.orchestrators === null) return text.unknown;
  const found = props.orchestrators.find((o) => o.projects.includes(props.project.id));
  if (!found) return projectText.noOrchestrator;
  if (found.stopped.includes(props.project.id)) return orchestratorText.stopped;
  return found.environment === "local" ? text.workstation : text.serviceOn(found.environment);
});
/** `null`: not known. */
const rules = computed(() => rulesOf(props.rules?.items ?? [], props.project.id)?.rules ?? null);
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
      <a class="btn" :href="href('workspaces', 'new')">{{ text.newWorkspace }}</a>
      <a
        v-for="repository in onGithub"
        :key="repository"
        class="btn primary"
        :href="href('new-project', repository)"
        :aria-label="projectText.deployName(repository)"
        >{{ projectText.deploy }}</a
      >
    </template>
  </PageHeader>
  <div v-if="commands === 'notDeclared'" class="banner" data-severity="info">
    <p><strong>{{ projectText.noCommandTitle }}</strong> {{ projectText.noCommandDetail }}</p>
  </div>
  <div class="card summary">
    <dl>
      <dt>{{ text.group }}</dt>
      <dd>
        <a v-if="project.group" class="inline" :href="href('groups', project.group)">{{ project.group }}</a>
        <template v-else>{{ text.noGroup }}</template>
      </dd>
      <template v-if="onGithub.length">
        <dt>{{ projectText.githubRepository }}</dt>
        <dd class="mono">{{ onGithub.join(", ") }}</dd>
      </template>
      <dt>{{ text.defaultBranch }}</dt>
      <dd class="mono">{{ distinct(repositories.map((r) => r.default_branch)) || text.unknown }}</dd>
      <dt>{{ text.pinned }}</dt>
      <dd>
        <span class="mono">{{ minimums.join(", ") || text.noPin }}</span>
        <span v-if="satisfied !== null" class="badge" :data-severity="satisfied ? 'ok' : 'warning'">
          {{ satisfied ? projectText.satisfied(version!) : projectText.unsatisfied(version!) }}
        </span>
      </dd>
      <template v-if="commands">
        <dt>{{ projectText.commands }}</dt>
        <dd>
          <span class="badge" :data-severity="commands === 'declared' ? 'ok' : 'warning'">{{ projectText[commands] }}</span>
        </dd>
      </template>
      <dt>{{ projectText.orchestrator }}</dt>
      <dd>
        {{ place }}
        <a class="inline" :href="href('orchestrator', 'projects')" :aria-label="projectText.manageName">{{ projectText.manage }}</a>
      </dd>
    </dl>
  </div>

  <section aria-labelledby="project-clones">
    <h2 id="project-clones">{{ text.clones }}</h2>
    <p v-if="project.clones.length === 0" class="detail">{{ text.noClone }}</p>
    <div v-else class="scroll" role="region" tabindex="0" :aria-label="text.clonesCaption">
      <table>
        <caption class="visually-hidden">{{ text.clonesCaption }}</caption>
        <thead>
          <tr>
            <th v-for="column in text.cloneColumns" :key="column" scope="col">{{ column }}</th>
            <th scope="col">{{ text.keyColumn }}</th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="{ environment, repository } in project.clones" :key="environment.name">
            <th scope="row">
              <a :href="href('environments', environment.name)">{{ environment.name }}</a>
              <span v-if="environment.status !== 'ok'" class="detail stale">{{ text.stale }}</span>
            </th>
            <td><code>{{ repository.key.fingerprint ?? "—" }}</code></td>
            <td>{{ repository.last_fetch ? dateTime(repository.last_fetch) : text.never }}</td>
            <td>
              <KeyCheck v-if="environment.status === 'ok'" :client="client" :environment="environment.name" :repository="repository" />
              <span v-else class="detail">{{ text.noActionStale }}</span>
            </td>
          </tr>
        </tbody>
      </table>
    </div>
  </section>

  <section aria-labelledby="project-workspaces">
    <h2 id="project-workspaces">{{ text.sections.workspaces }}</h2>
    <p v-if="rows.length === 0" class="detail">{{ text.noWorkspace }}</p>
    <WorkspaceTable v-else :client="client" :caption="text.caption(project.id)" :rows="rows" show-environment />
  </section>

  <AgentTable :client="client" :project="project" :rules="rules ?? []" :part="part" />

  <section aria-labelledby="project-rules">
    <div class="section-head">
      <h2 id="project-rules">{{ text.sections.rules }}</h2>
      <a class="inline" :href="href('rules', project.id)">{{ rulesText.manage }}</a>
    </div>
    <p v-if="rules === null" class="detail">{{ rulesText.unknownTitle }}</p>
    <p v-else-if="rules.length === 0" class="detail">{{ rulesText.none(project.id) }}</p>
    <div v-else class="scroll" role="region" tabindex="0" :aria-label="rulesText.caption(project.id)">
      <table class="rule-list">
        <caption class="visually-hidden">{{ rulesText.caption(project.id) }}</caption>
        <thead>
          <tr><th v-for="column in rulesText.listColumns" :key="column" scope="col">{{ column }}</th></tr>
        </thead>
        <tbody>
          <tr v-for="rule in rules" :key="rule.name">
            <th scope="row">{{ rule.title }}</th>
            <td>{{ ruleTrigger(rule.trigger) }}</td>
            <td>
              <a v-if="rule.action.kind === 'agent'" class="inline" :href="agentHref(project.id, rule.action.agent)">{{ agentName(rule.action.agent) }}</a>
              <code v-else>{{ commandText(rule.action.argv) }}</code>
              <span v-if="rule.agent_active === false" class="badge" data-severity="warning">{{ rulesText.agentOff }}</span>
            </td>
            <td>{{ isEnabled(rule) ? rule.environments.filter((e) => e.enabled).map((e) => e.name).join(", ") : rulesText.nowhere }}</td>
          </tr>
        </tbody>
      </table>
    </div>
  </section>
</template>
