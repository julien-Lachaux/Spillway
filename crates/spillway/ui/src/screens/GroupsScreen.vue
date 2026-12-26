<script setup lang="ts">
import PageHeader from "../components/PageHeader.vue";
import { computed } from "vue";

import type { Project } from "../model";
import { href } from "../route";
import { text } from "../strings";

const props = defineProps<{ projects: Project[] }>();

/** A group is the first part of its projects' identifiers. */
const groups = computed(() => {
  const found = new Map<string, Project[]>();
  for (const project of props.projects) {
    if (project.group === null) continue;
    found.set(project.group, [...(found.get(project.group) ?? []), project]);
  }
  return [...found].sort(([a], [b]) => a.localeCompare(b));
});
const loose = computed(() => props.projects.filter((p) => p.group === null));
const workspaces = (projects: Project[]) =>
  projects.reduce((total, p) => total + p.workspaces.length, 0);
</script>

<template>
  <PageHeader :subtitle="text.groupsAbout" />
  <p v-if="groups.length === 0" class="detail">{{ text.noGroupYet }}</p>
  <div v-else class="scroll" role="region" tabindex="0" :aria-label="text.sections.groups">
    <table>
      <caption class="visually-hidden">{{ text.sections.groups }}</caption>
      <thead>
        <tr><th v-for="column in text.groupColumns" :key="column" scope="col">{{ column }}</th></tr>
      </thead>
      <tbody>
        <tr v-for="[name, members] in groups" :key="name">
          <th scope="row"><a :href="href('groups', name)">{{ name }}</a></th>
          <td>
            <a v-for="project in members" :key="project.id" class="clone" :href="href('projects', project.id)">{{ project.id }}</a>
          </td>
          <td>{{ workspaces(members) }}</td>
        </tr>
      </tbody>
    </table>
  </div>
  <section v-if="loose.length" aria-labelledby="groups-loose">
    <h2 id="groups-loose">{{ text.ungrouped }}</h2>
    <ul class="chips">
      <li v-for="project in loose" :key="project.id">
        <a :href="href('projects', project.id)">{{ project.id }}</a>
      </li>
    </ul>
  </section>
</template>
