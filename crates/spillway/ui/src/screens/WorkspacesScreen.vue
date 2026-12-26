<script setup lang="ts">
import PageHeader from "../components/PageHeader.vue";
import { computed, nextTick, ref, shallowRef, useId, watch } from "vue";

import SelectBox from "../components/SelectBox.vue";
import ActionButton from "../components/ActionButton.vue";
import RouteProbe from "../components/RouteProbe.vue";
import WorkStatus from "../components/WorkStatus.vue";
import WorkspaceTable, { type WorkspaceRow } from "../components/WorkspaceTable.vue";
import type { DataClient } from "../data/client";
import type { EnvironmentSnapshot, Reading, Route, Worktree } from "../data/types";
import { dateTime } from "../format";
import { environmentName, hasRole } from "../model";
import { href } from "../route";
import { text } from "../strings";

const props = defineProps<{ client: DataClient; environments: EnvironmentSnapshot[] }>();

const environment = ref("");
const project = ref("");
const environmentId = useId();
const projectId = useId();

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
      <label :for="environmentId">{{ text.filterEnvironment }}</label>
      <SelectBox
        :id="environmentId"
        v-model="environment"
        :options="[{ value: '', label: text.allEnvironments }, ...dev.map((e) => ({ value: e.name, label: e.name }))]"
      />
    </p>
    <p>
      <label :for="projectId">{{ text.filterProject }}</label>
      <SelectBox
        :id="projectId"
        v-model="project"
        :options="[{ value: '', label: text.allProjects }, ...projects.map((name) => ({ value: name, label: name }))]"
      />
    </p>
    <p role="status" class="detail">{{ text.workspaceCount(rows.length) }}</p>
  </div>

  <p v-if="unread.length" class="reason">{{ text.notRead(unread.join(", ")) }}</p>
  <WorkspaceTable v-if="rows.length" :client="client" :caption="text.sections.workspaces" :rows="rows" show-environment />
  <div v-else-if="environment || project">
    <p class="detail">{{ text.noMatch }}</p>
    <p><button type="button" @click="clearFilters">{{ text.clearFilters }}</button></p>
  </div>
  <p v-else class="detail">{{ text.noWorkspace }}</p>

  <section aria-labelledby="leftovers">
    <h2 id="leftovers">{{ text.leftovers }}</h2>
    <p v-if="listed === undefined" role="status">{{ text.loading }}</p>
    <template v-else>
      <p v-if="leftovers.unchecked.length" class="detail">{{ text.leftoversUnchecked(leftovers.unchecked.join(", ")) }}</p>
      <p v-if="!leftovers.worktrees.length && !leftovers.routes.length" class="detail">{{ text.noLeftover }}</p>
      <div v-else class="scroll" role="region" tabindex="0" :aria-label="text.leftoversTable">
        <table>
          <caption class="visually-hidden">{{ text.leftoversTable }}</caption>
          <thead>
            <tr>
              <th v-for="column in text.leftoverColumns" :key="column" scope="col">{{ column }}</th>
              <th scope="col">{{ text.actionsColumn }}</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="{ name, worktree, readAt } in leftovers.worktrees" :key="`${name}/${worktree.path}`">
              <th scope="row">{{ text.leftoverWorktree }}</th>
              <td><a :href="href('environments', name)">{{ name }}</a></td>
              <td>
                {{ worktree.project }} · {{ worktree.branch ?? "—" }}
                <code class="detail">{{ worktree.path }}</code>
              </td>
              <td>
                <WorkStatus :worktree="worktree" />
                <span v-if="readAt" class="detail stale">{{ text.readOn(dateTime(readAt)) }}</span>
              </td>
              <td>
                <span v-if="readAt || !answering(name)" class="detail">{{ text.noActionStale }}</span>
                <ActionButton
                  v-else
                  :label="text.removeLeftover"
                  :name="text.removeWorktreeName(worktree.path)"
                  :done="text.worktreeRemoved"
                  :confirm="{ title: text.removeWorktreeTitle, detail: text.removeWorktreeDetail(worktree.path) }"
                  hold
                  :action="() => removeAndList(() => client.removeWorktree(name, worktree.path))"
                />
              </td>
            </tr>
            <tr v-for="{ name, route } in leftovers.routes" :key="`${name}/${route.host}`">
              <th scope="row">{{ text.leftoverRoute }}</th>
              <td><a :href="href('environments', name)">{{ name }}</a></td>
              <td><code>{{ route.url ?? route.host ?? "—" }}</code></td>
              <td><span class="detail">{{ text.leftoverOrphan }}</span></td>
              <td>
                <span v-if="!answering(name)" class="detail">{{ text.noActionStale }}</span>
                <span v-else-if="route.host === null" class="detail">{{ text.noAddress }}</span>
                <template v-else>
                  <RouteProbe :client="client" :environment="name" :host="route.host" />
                  <ActionButton
                    :label="text.removeLeftover"
                    :name="text.removeRouteName(route.host)"
                    :done="text.routeRemoved"
                    :confirm="{ title: text.removeRouteTitle, detail: text.removeRouteDetail(route.host) }"
                    hold
                    :action="() => removeAndList(() => client.removeRoute(name, route.host!))"
                  />
                </template>
              </td>
            </tr>
          </tbody>
        </table>
      </div>
    </template>
  </section>
</template>
