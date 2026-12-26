<script setup lang="ts">
import PageHeader from "../components/PageHeader.vue";
import { computed } from "vue";

import KeyCheck from "../components/KeyCheck.vue";
import WorkspaceTable from "../components/WorkspaceTable.vue";
import { dateTime } from "../format";
import type { DataClient } from "../data/client";
import type { Project } from "../model";
import { href } from "../route";
import { text } from "../strings";

const props = defineProps<{ client: DataClient; project: Project }>();

const distinct = (values: (string | null)[]) => [...new Set(values.filter((v) => v !== null))].join(", ");
const repositories = computed(() => props.project.clones.map((c) => c.repository));
/** `owner/repo` of the clones on GitHub. */
const onGithub = computed(() => [
  ...new Set(
    repositories.value.flatMap((r) => /^github\/([^/]+\/[^/]+)$/.exec(r.remote)?.[1] ?? []),
  ),
]);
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
      {{ text.repository }} <span class="mono">{{ distinct(repositories.map((r) => r.remote)) || text.unknown }}</span>
    </template>
    <template #actions>
      <a class="btn" :href="href('workspaces', 'new')">{{ text.newWorkspace }}</a>
      <a v-for="repository in onGithub" :key="repository" class="btn primary" :href="href('new-project', repository)">{{ text.deployTo(repository) }}</a>
    </template>
  </PageHeader>
  <div class="card">
    <dl>
      <dt>{{ text.group }}</dt>
      <dd>{{ project.group ?? text.noGroup }}</dd>
      <dt>{{ text.defaultBranch }}</dt>
      <dd class="mono">{{ distinct(repositories.map((r) => r.default_branch)) || text.unknown }}</dd>
      <dt>{{ text.pinned }}</dt>
      <dd class="mono">{{ distinct(repositories.map((r) => r.min_version)) || text.noPin }}</dd>
    </dl>
    <p v-if="repositories.length && repositories.every((r) => !r.has_up_command)" class="detail">{{ text.noUpCommand }}</p>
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
</template>
