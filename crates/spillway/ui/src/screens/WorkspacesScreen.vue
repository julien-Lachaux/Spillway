<script setup lang="ts">
import { computed, ref, useId } from "vue";

import WorkStatus from "../components/WorkStatus.vue";
import WorkspaceTable, { type WorkspaceRow } from "../components/WorkspaceTable.vue";
import type { DataClient } from "../data/client";
import type { EnvironmentSnapshot, Reading, Route, Worktree } from "../data/types";
import { dateTime } from "../format";
import { useLoad } from "../load";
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
const wanted = (name: string) => environment.value === "" || environment.value === name;

/** Worktrees and routes of each environment; `null`: unknown. Old worktrees have a date. */
const listed = useLoad(async () => {
  const answers = dev.value.map(async (e) => {
    const [worktrees, routes] = await Promise.all([
      props.client.listWorktrees(e.name).catch(() => null),
      props.client.listRoutes(e.name).catch(() => null),
    ]);
    return [e.name, { worktrees, routes }] as const;
  });
  return new Map<string, { worktrees: Reading<Worktree> | null; routes: Route[] | null }>(
    await Promise.all(answers),
  );
});

const rows = computed<WorkspaceRow[]>(() =>
  dev.value
    .filter((e) => wanted(e.name))
    .flatMap((e) =>
      (e.workspaces ?? [])
        .filter((w) => project.value === "" || w.project === project.value)
        .map((workspace) => ({
          environment: e.name,
          stale: e.status !== "ok",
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
  <div class="filters">
    <p>
      <label :for="environmentId">{{ text.filterEnvironment }}</label>
      <select :id="environmentId" v-model="environment">
        <option value="">{{ text.allEnvironments }}</option>
        <option v-for="e in dev" :key="e.name" :value="e.name">{{ e.name }}</option>
      </select>
    </p>
    <p>
      <label :for="projectId">{{ text.filterProject }}</label>
      <select :id="projectId" v-model="project">
        <option value="">{{ text.allProjects }}</option>
        <option v-for="name in projects" :key="name" :value="name">{{ name }}</option>
      </select>
    </p>
    <p role="status" class="detail">{{ text.workspaceCount(rows.length) }}</p>
  </div>

  <p v-if="unread.length" class="reason">{{ text.notRead(unread.join(", ")) }}</p>
  <WorkspaceTable v-if="rows.length" :caption="text.sections.workspaces" :rows="rows" show-environment />
  <p v-else class="detail">{{ environment || project ? text.noMatch : text.noWorkspace }}</p>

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
            <tr><th v-for="column in text.leftoverColumns" :key="column" scope="col">{{ column }}</th></tr>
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
            </tr>
            <tr v-for="{ name, route } in leftovers.routes" :key="`${name}/${route.host}`">
              <th scope="row">{{ text.leftoverRoute }}</th>
              <td><a :href="href('environments', name)">{{ name }}</a></td>
              <td><code>{{ route.url ?? route.host ?? "—" }}</code></td>
              <td><span class="detail">{{ text.leftoverOrphan }}</span></td>
            </tr>
          </tbody>
        </table>
      </div>
    </template>
  </section>
</template>
