<script setup lang="ts">
import BaseButton from "../components/BaseButton.vue";
import EmptyState from "../components/EmptyState.vue";
import FormField from "../components/FormField.vue";
import PageHeader from "../components/PageHeader.vue";
import { computed, nextTick, ref, shallowRef, useId, watch } from "vue";

import SelectBox from "../components/SelectBox.vue";
import Leftovers from "../components/Leftovers.vue";
import WorkspaceTable, { type WorkspaceRow } from "../components/WorkspaceTable.vue";
import type { DataClient } from "../data/client";
import type { EnvironmentSnapshot, Reading, Route, Worktree } from "../data/types";
import { environmentName, hasRole } from "../model";
import { href } from "../route";
import { emptyText, listText, text } from "../strings";

const props = defineProps<{ client: DataClient; environments: EnvironmentSnapshot[] }>();

const environment = ref("");
const project = ref("");
const environmentId = useId();

const dev = computed(() =>
  props.environments.filter(
    (e): e is EnvironmentSnapshot & { name: string } => e.name !== null && hasRole(e, "dev"),
  ),
);
const projects = computed(() =>
  [...new Set(dev.value.flatMap((e) => e.workspaces?.map((w) => w.project) ?? []))].sort(),
);
async function clearFilters(): Promise<void> {
  environment.value = "";
  project.value = "";
  // The button goes with the filters.
  await nextTick();
  document.getElementById(environmentId)?.focus();
}
const wanted = (name: string) => environment.value === "" || environment.value === name;

type Listed = Map<string, { worktrees: Reading<Worktree> | null; routes: Route[] | null }>;

/** Worktrees and routes of each environment; `null`: unknown. Old worktrees have a date. */
const listed = shallowRef<Listed>();
let asked = 0;

/** The last lists stay shown while they are read again, with what an action said of a row. */
async function list(): Promise<void> {
  const mine = ++asked;
  const answers = dev.value.map(async (e) => {
    const [worktrees, routes] = await Promise.all([
      props.client.listWorktrees(e.name).catch(() => null),
      props.client.listRoutes(e.name).catch(() => null),
    ]);
    return [e.name, { worktrees, routes }] as const;
  });
  const found = new Map(await Promise.all(answers));
  if (mine === asked) listed.value = found;
}
watch(dev, list, { immediate: true });

/** A removed row is gone before the action is announced, so that the focus is put back. */
async function removeAndList(remove: () => Promise<void>): Promise<void> {
  try {
    await remove();
  } finally {
    await list();
  }
}

const answering = (name: string) => dev.value.some((e) => e.name === name && e.status === "ok");

const rows = computed<WorkspaceRow[]>(() =>
  dev.value
    .filter((e) => wanted(e.name))
    .flatMap((e) =>
      (e.workspaces ?? [])
        .filter((w) => project.value === "" || w.project === project.value)
        .map((workspace) => ({
          environment: e.name,
          stale: e.status !== "ok",
          seenAt: e.last_contact,
          workspace,
          worktree: listed.value?.get(e.name)?.worktrees?.items.find((t) => t.workspace === workspace.slug),
          readAt: listed.value?.get(e.name)?.worktrees?.observed_at,
        })),
    ),
);
const unread = computed(() => dev.value.filter((e) => wanted(e.name) && !e.workspaces).map(environmentName));

const full = computed(() =>
  dev.value
    .filter((e) => wanted(e.name) && e.status === "ok" && e.info && e.workspaces)
    .filter((e) => e.workspaces!.length >= e.info!.limits.max_workspaces)
    .map((e) => e.name),
);

const leftovers = computed(() => {
  const names = dev.value.map((e) => e.name).filter(wanted);
  return {
    worktrees: names.flatMap((name) => {
      const reading = listed.value?.get(name)?.worktrees;
      return (reading?.items ?? [])
        .filter((t) => t.workspace === null && !t.main && (project.value === "" || t.project === project.value))
        .map((worktree) => ({ name, worktree, readAt: reading!.observed_at }));
    }),
    // A route without a workspace belongs to no known project.
    routes: names.flatMap((name) =>
      (project.value === "" ? (listed.value?.get(name)?.routes ?? []) : [])
        .filter((r) => r.workspace === null)
        .map((route) => ({ name, route })),
    ),
    unchecked: names.filter((name) => {
      const found = listed.value?.get(name);
      return found !== undefined && (found.routes === null || found.worktrees?.observed_at !== null);
    }),
  };
});
</script>

<template>
  <PageHeader>
    <template #actions><a class="btn primary" :href="href('workspaces', 'new')">{{ text.newWorkspace }}</a></template>
  </PageHeader>
  <div class="filters">
    <p>
      <FormField :id="environmentId" :label="text.filterEnvironment" v-slot="field">
        <SelectBox
          v-bind="field"
          v-model="environment"
          :options="[{ value: '', label: text.allEnvironments }, ...dev.map((e) => ({ value: e.name, label: e.name }))]"
        />
      </FormField>
    </p>
    <p>
      <FormField :label="text.filterProject" v-slot="field">
        <SelectBox
          v-bind="field"
          v-model="project"
          :options="[{ value: '', label: text.allProjects }, ...projects.map((name) => ({ value: name, label: name }))]"
        />
      </FormField>
    </p>
    <p role="status" class="detail">{{ text.workspaceCount(rows.length) }}</p>
  </div>

  <p v-if="unread.length" class="reason">{{ text.notRead(unread.join(", ")) }}</p>
  <WorkspaceTable v-if="rows.length" :client="client" :caption="text.sections.workspaces" :rows="rows" show-environment />
  <EmptyState v-else-if="environment || project" :title="text.noResultFound">
    {{ text.noMatch }}
    <template #actions>
      <BaseButton @click="clearFilters">{{ text.clearFilters }}</BaseButton>
    </template>
  </EmptyState>
  <EmptyState v-else :title="emptyText.workspaces.title">
    {{ emptyText.workspaces.why }}
    <template #actions>
      <a class="btn primary" :href="href('workspaces', 'new')">{{ text.newWorkspace }}</a>
    </template>
  </EmptyState>

  <p v-if="rows.length && full.length" class="detail">{{ listText.slotFootnote(full.join(", ")) }}</p>

  <Leftovers
    :client="client"
    :worktrees="leftovers.worktrees"
    :routes="leftovers.routes"
    :unchecked="leftovers.unchecked"
    :loading="listed === undefined"
    :answering="answering"
    :removing="removeAndList"
    show-environment
  />
</template>
