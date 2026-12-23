<script setup lang="ts">
import { computed, nextTick, onMounted, ref, shallowRef, useTemplateRef, watch } from "vue";

import type { DataClient } from "./data/client";
import type { EnvironmentSnapshot, Issue, ProjectGroup } from "./data/types";
import { href, screens, useRoute } from "./route";
import EnvironmentScreen from "./screens/EnvironmentScreen.vue";
import EnvironmentsScreen from "./screens/EnvironmentsScreen.vue";
import { linked } from "./model";
import OverviewScreen from "./screens/OverviewScreen.vue";
import ProjectScreen from "./screens/ProjectScreen.vue";
import ProjectsScreen from "./screens/ProjectsScreen.vue";
import RunnersScreen from "./screens/RunnersScreen.vue";
import WorkspaceScreen from "./screens/WorkspaceScreen.vue";
import WorkspacesScreen from "./screens/WorkspacesScreen.vue";
import { text } from "./strings";

const props = defineProps<{ client: DataClient }>();

const environments = shallowRef<EnvironmentSnapshot[] | null>(null);
const issues = shallowRef<Issue[]>([]);
const projects = shallowRef<ProjectGroup[]>([]);
const failed = ref(false);
const route = useRoute();
const environment = computed(() =>
  route.value.screen === "environments" && route.value.item !== null
    ? (environments.value?.find(
        (e): e is EnvironmentSnapshot & { name: string } => e.name === route.value.item,
      ) ?? null)
    : null,
);
const linkedProjects = computed(() =>
  projects.value.map((p) => linked(p, environments.value ?? [])),
);
const project = computed(() =>
  route.value.screen === "projects" && route.value.item !== null
    ? (linkedProjects.value.find((p) => p.id === route.value.item) ?? null)
    : null,
);
/** The item of a workspace is `<environment>/<slug>`: a slug is unique per environment only. */
const workspace = computed(() => {
  const { screen, item } = route.value;
  if (screen !== "workspaces" || item === null) return null;
  for (const e of environments.value ?? []) {
    const found = e.workspaces?.find((w) => `${e.name}/${w.slug}` === item);
    if (found && e.name !== null) {
      return { environment: e as EnvironmentSnapshot & { name: string }, workspace: found };
    }
  }
  return null;
});
const title = computed(
  () =>
    environment.value?.name ??
    project.value?.id ??
    workspace.value?.workspace.slug ??
    text.sections[route.value.screen],
);
const content = useTemplateRef("content");
const heading = useTemplateRef("heading");

async function load(): Promise<void> {
  failed.value = false;
  try {
    const [all, waiting, grouped] = await Promise.all([
      props.client.listEnvironments(),
      props.client.attention(),
      props.client.projects(),
    ]);
    issues.value = waiting;
    projects.value = grouped;
    environments.value = all;
  } catch {
    failed.value = true;
  }
}

onMounted(load);
watch(title, (value) => (document.title = `${value} · Spillway`), { immediate: true });
// A new screen is announced by moving the focus to its title.
watch(route, async () => {
  await nextTick();
  heading.value?.focus();
});
</script>

<template>
  <a class="skip" href="#content" @click.prevent="content?.focus()">{{ text.skip }}</a>
  <div class="shell">
    <nav class="sidebar" :aria-label="text.sectionsLabel">
      <ul>
        <li v-for="screen in screens" :key="screen">
          <a :href="href(screen)" :aria-current="route.screen === screen ? 'page' : undefined">
            {{ text.sections[screen] }}
          </a>
        </li>
      </ul>
    </nav>
    <main id="content" ref="content" tabindex="-1">
      <h1 ref="heading" tabindex="-1">{{ title }}</h1>
      <div v-if="failed" role="alert">
        <p>{{ text.loadFailed }}</p>
        <button type="button" @click="load">{{ text.retry }}</button>
      </div>
      <p v-else-if="environments === null" role="status">{{ text.loading }}</p>
      <p v-else-if="environments.length === 0">{{ text.none }}</p>
      <OverviewScreen
        v-else-if="route.screen === 'overview'"
        :client="client"
        :environments="environments"
        :issues="issues"
      />
      <RunnersScreen v-else-if="route.screen === 'runners'" :client="client" :environments="environments" />
      <template v-else-if="route.screen === 'workspaces'">
        <WorkspacesScreen v-if="route.item === null" :client="client" :environments="environments" />
        <WorkspaceScreen v-else-if="workspace" :key="route.item" :client="client" v-bind="workspace" />
        <template v-else>
          <p>{{ text.unknownWorkspace }}</p>
          <p><a :href="href('workspaces')">{{ text.allWorkspaces }}</a></p>
        </template>
      </template>
      <template v-else-if="route.screen === 'projects'">
        <ProjectsScreen
          v-if="route.item === null"
          :environments="environments"
          :projects="linkedProjects"
        />
        <ProjectScreen v-else-if="project" :key="project.id" :project="project" />
        <template v-else>
          <p>{{ text.unknownProject }}</p>
          <p><a :href="href('projects')">{{ text.allProjectsBack }}</a></p>
        </template>
      </template>
      <EnvironmentsScreen v-else-if="route.item === null" :environments="environments" />
      <EnvironmentScreen
        v-else-if="environment"
        :key="environment.name"
        :client="client"
        :environments="environments"
        :environment="environment"
      />
      <template v-else>
        <p>{{ text.unknownEnvironment }}</p>
        <p><a :href="href('environments')">{{ text.backToList }}</a></p>
      </template>
    </main>
  </div>
</template>
