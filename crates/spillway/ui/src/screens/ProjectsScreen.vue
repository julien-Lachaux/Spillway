<script setup lang="ts">
import DataTable from "../components/DataTable.vue";
import EmptyState from "../components/EmptyState.vue";
import PageHeader from "../components/PageHeader.vue";
import PausedBriefs from "../components/PausedBriefs.vue";
import StatePill from "../components/StatePill.vue";
import UnfinishedDeployments from "../components/UnfinishedDeployments.vue";
import { computed } from "vue";

import type { DataClient } from "../data/client";
import type { Collected, EnvironmentSnapshot, Issue, ProjectRules } from "../data/types";
import { isEnabled, rulesOf, unreadRepositories, type Project } from "../model";
import { href } from "../route";
import { emptyText, listText, rulesText, text } from "../strings";

const props = defineProps<{ client: DataClient; environments: EnvironmentSnapshot[]; projects: Project[]; rules: Collected<ProjectRules> | null; issues: Issue[] }>();

const unread = computed(() => unreadRepositories(props.environments));
const distinct = (values: (string | null)[]) => [...new Set(values.filter((v) => v !== null))].join(", ");
const remote = (project: Project) =>
  distinct(project.clones.map((c) => c.repository.remote?.replace(/^github\//, "") ?? null));
const pinned = (project: Project) => distinct(project.clones.map((c) => c.repository.min_version));
const ruleCount = (project: Project) => {
  const found = rulesOf(props.rules?.items ?? [], project.id);
  return found && rulesText.count(found.rules.filter(isEnabled).length, found.rules.length);
};
/** The environments where GitHub refuses the key of the project, as last checked. */
const revoked = (project: Project) =>
  props.issues.flatMap((i) => (i.type === "key-revoked" && i.project === project.id ? [i.environment] : [])).join(", ");
const withoutCommand = (project: Project) =>
  project.clones.length > 0 && project.clones.every((c) => !c.repository.has_up_command);
</script>

<template>
  <PageHeader>
    <template #actions>
      <a class="btn primary" :href="href('new-project')">{{ listText.createProject }}</a>
      <a class="btn" :href="href('new-project', 'existing')">{{ listText.linkRepository }}</a>
    </template>
  </PageHeader>
  <PausedBriefs :client="client" />
  <UnfinishedDeployments :client="client" />
  <p v-if="unread.length" class="reason">{{ text.repositoriesNotRead(unread.join(", ")) }}</p>
  <EmptyState v-if="projects.length === 0" :title="emptyText.projects.title">
    {{ emptyText.projects.why }}
    <template #actions>
      <a class="btn primary" :href="href('new-project')">{{ listText.createProject }}</a>
      <a class="btn" :href="href('new-project', 'existing')">{{ listText.linkRepository }}</a>
    </template>
  </EmptyState>
  <DataTable v-else :caption="text.sections.projects" :columns="text.projectColumns">
    <tr v-for="project in projects" :key="project.id">
      <th scope="row">
        <a :href="href('projects', project.id)">{{ project.id }}</a>
        <span v-if="withoutCommand(project)" class="detail">{{ text.noUpCommand }}</span>
      </th>
      <td>{{ project.group ?? text.noGroup }}</td>
      <td><code>{{ remote(project) || text.unknown }}</code></td>
      <td>
        <span v-if="project.clones.length === 0" class="detail">{{ text.noClone }}</span>
        <span v-for="{ environment } in project.clones" :key="environment.name" class="clone">
          <a :href="href('environments', environment.name)">{{ environment.name }}</a>
          <span v-if="environment.status !== 'ok'" class="detail stale">{{ text.stale }}</span>
        </span>
        <StatePill v-if="revoked(project)" severity="warning">{{ listText.revokedOn(revoked(project)) }}</StatePill>
      </td>
      <td class="mono">{{ pinned(project) || text.noPin }}</td>
      <td>{{ project.workspaces.length }}</td>
      <td>
        <a v-if="ruleCount(project)" :href="href('rules', project.id)" :aria-label="`${rulesText.manageOf(project.id)} : ${ruleCount(project)}`">{{ ruleCount(project) }}</a>
        <template v-else>{{ text.unknown }}</template>
      </td>
    </tr>
  </DataTable>
</template>
