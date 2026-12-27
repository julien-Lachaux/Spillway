<script setup lang="ts">
import { computed } from "vue";

import PageHeader from "../components/PageHeader.vue";
import StatePill from "../components/StatePill.vue";
import type { KnownGroup } from "../data/types";
import { agreed, repositoryName, type Project } from "../model";
import { href } from "../route";
import { groupText, text } from "../strings";

const props = defineProps<{ groups: KnownGroup[]; projects: Project[] }>();

const rows = computed(() =>
  props.groups.map((group) => {
    const members = props.projects.filter((p) => p.group === group.name);
    const workspaces = members.reduce((total, p) => total + p.workspaces.length, 0);
    return { group, value: agreed(group), members, workspaces };
  }),
);
const loose = computed(() => props.projects.filter((p) => p.group === null));
</script>

<template>
  <PageHeader :subtitle="text.groupsAbout">
    <template #actions>
      <a class="btn primary" :href="href('new-group')">{{ groupText.create }}</a>
    </template>
  </PageHeader>
  <p v-if="groups.length === 0" class="detail"><strong>{{ text.noGroupYet }}</strong> {{ text.noGroupDetail }}</p>
  <div v-else class="scroll" role="region" tabindex="0" :aria-label="text.sections.groups">
    <table>
      <caption class="visually-hidden">{{ text.sections.groups }}</caption>
      <thead>
        <tr><th v-for="column in text.groupColumns" :key="column" scope="col">{{ column }}</th></tr>
      </thead>
      <tbody>
        <tr v-for="{ group, value, members, workspaces } in rows" :key="group.name">
          <th scope="row">
            <a :href="href('groups', group.name)">{{ group.name }}</a>
            <span v-if="value?.description" class="detail wrap">{{ value.description }}</span>
          </th>
          <td>
            <a v-for="project in members" :key="project.id" class="clone" :href="href('projects', project.id)">{{ project.id }}</a>
            <span v-if="members.length === 0" class="detail">{{ text.noGroup }}</span>
          </td>
          <td>{{ workspaces }}</td>
          <td>
            <StatePill v-if="group.values.length > 1" severity="warning">{{ groupText.differ }}</StatePill>
            <code v-else-if="value?.context">{{ repositoryName(value.context) }}</code>
            <span v-else class="detail">{{ text.noGroup }}</span>
          </td>
        </tr>
      </tbody>
    </table>
  </div>
  <p v-if="loose.length" class="detail">
    {{ text.ungrouped }}
    <template v-for="(project, index) in loose" :key="project.id"
      >{{ index ? ", " : "" }}<a class="inline" :href="href('projects', project.id)">{{ project.id }}</a></template
    >.
  </p>
</template>
