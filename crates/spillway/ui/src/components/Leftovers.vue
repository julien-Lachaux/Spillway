<script setup lang="ts">
// What outlived its application: worktrees and URLs without a workspace.
import type { DataClient } from "../data/client";
import type { Route, Worktree } from "../data/types";
import { dateTime } from "../format";
import { useGithub } from "../github";
import { detailText, text } from "../strings";
import ActionButton from "./ActionButton.vue";
import AddressLink from "./AddressLink.vue";
import BranchLink from "./BranchLink.vue";
import DataTable from "./DataTable.vue";
import RouteProbe from "./RouteProbe.vue";
import WorkStatus from "./WorkStatus.vue";

const github = useGithub();
defineProps<{
  client: DataClient;
  worktrees: { name: string; worktree: Worktree; readAt: string | null }[];
  routes: { name: string; route: Route }[];
  /** Environments whose lists are missing or old. */
  unchecked: string[];
  answering: (name: string) => boolean;
  /** A removal, then the lists read again. */
  removing: (remove: () => Promise<void>) => Promise<void>;
}>();
</script>

<template>
  <section aria-labelledby="leftovers">
    <div class="section-head">
      <h2 id="leftovers">{{ text.leftovers }}</h2>
      <span class="detail">{{ detailText.leftoverCounts(worktrees.length, routes.length) }}</span>
    </div>
    <p v-if="unchecked.length" class="detail">{{ text.leftoversUnchecked(unchecked.join(", ")) }}</p>
    <DataTable :caption="text.leftoversTable" :columns="[...text.leftoverColumns, text.actionsColumn]">
      <tr v-for="{ name, worktree, readAt } in worktrees" :key="`${name}/${worktree.path}`">
        <th scope="row">{{ text.leftoverWorktree }}</th>
        <td>
          {{ worktree.project }} ·
          <BranchLink
            v-if="worktree.branch"
            :branch="worktree.branch"
            :repository="github.repository(name, worktree.project)"
            :there="worktree.ahead !== null"
          />
          <template v-else>—</template>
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
            tone="danger"
            :action="() => removing(() => client.removeWorktree(name, worktree.path))"
          />
        </td>
      </tr>
      <tr v-for="{ name, route } in routes" :key="`${name}/${route.host}`">
        <th scope="row">{{ text.leftoverRoute }}</th>
        <td><AddressLink v-if="route.url" :url="route.url" no-copy /><code v-else>{{ route.host ?? "—" }}</code></td>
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
              tone="danger"
              :action="() => removing(() => client.removeRoute(name, route.host!))"
            />
          </template>
        </td>
      </tr>
    </DataTable>
  </section>
</template>
