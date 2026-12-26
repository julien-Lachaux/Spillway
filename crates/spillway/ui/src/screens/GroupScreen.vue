<script setup lang="ts">
// The projects of one group. A group is the folder before the name of its projects.
import { computed } from "vue";

import type { Project } from "../model";
import { href } from "../route";
import { groupText, text } from "../strings";

const props = defineProps<{ group: string; projects: Project[] }>();

const members = computed(() => props.projects.filter((p) => p.group === props.group));
const repositories = (project: Project) =>
  [...new Set(project.clones.map((c) => c.repository.remote.replace(/^github\//, "")))].join(", ");
</script>

<template>
  <p v-if="members.length === 0" class="detail">{{ groupText.unknown }}</p>
  <section v-else aria-labelledby="group-projects">
    <h2 id="group-projects">{{ groupText.projects }}</h2>
    <div class="scroll" role="region" tabindex="0" :aria-label="groupText.caption(group)">
      <table>
        <caption class="visually-hidden">{{ groupText.caption(group) }}</caption>
        <thead>
          <tr><th v-for="column in groupText.columns" :key="column" scope="col">{{ column }}</th></tr>
        </thead>
        <tbody>
          <tr v-for="project in members" :key="project.id">
            <th scope="row"><a :href="href('projects', project.id)">{{ project.id }}</a></th>
            <td><code>{{ repositories(project) || text.unknown }}</code></td>
            <td>
              <span v-if="project.clones.length === 0" class="detail">{{ text.noClone }}</span>
              <span v-for="{ environment } in project.clones" :key="environment.name" class="clone">
                <a :href="href('environments', environment.name)">{{ environment.name }}</a>
                <span v-if="environment.status !== 'ok'" class="detail stale">{{ text.stale }}</span>
              </span>
            </td>
            <td>{{ project.workspaces.length }}</td>
          </tr>
        </tbody>
      </table>
    </div>
  </section>
</template>
