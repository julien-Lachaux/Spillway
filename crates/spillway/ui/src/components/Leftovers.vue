<script setup lang="ts">
// What outlived its application: worktrees and URLs without a workspace.
import type { DataClient } from "../data/client";
import type { Route, Worktree } from "../data/types";
import { dateTime } from "../format";
import { href } from "../route";
import { detailText, text } from "../strings";
import ActionButton from "./ActionButton.vue";
import RouteProbe from "./RouteProbe.vue";
import WorkStatus from "./WorkStatus.vue";

const props = defineProps<{
  client: DataClient;
  worktrees: { name: string; worktree: Worktree; readAt: string | null }[];
  routes: { name: string; route: Route }[];
  /** Environments whose lists are missing or old. */
  unchecked: string[];
  loading: boolean;
  answering: (name: string) => boolean;
  /** A removal, then the lists read again. */
  removing: (remove: () => Promise<void>) => Promise<void>;
  showEnvironment?: boolean;
}>();

const columns = () =>
  props.showEnvironment ? text.leftoverColumns : text.leftoverColumns.filter((_, index) => index !== 1);
</script>

<template>
  <section aria-labelledby="leftovers">
    <div class="section-head">
      <h2 id="leftovers">{{ text.leftovers }}</h2>
      <span v-if="!loading && (worktrees.length || routes.length)" class="detail">{{ detailText.leftoverCounts(worktrees.length, routes.length) }}</span>
    </div>
    <p v-if="loading" role="status">{{ text.loading }}</p>
    <template v-else>
      <p v-if="unchecked.length" class="detail">{{ text.leftoversUnchecked(unchecked.join(", ")) }}</p>
      <p v-if="!worktrees.length && !routes.length" class="detail">{{ text.noLeftover }}</p>
      <div v-else class="scroll" role="region" tabindex="0" :aria-label="text.leftoversTable">
        <table>
          <caption class="visually-hidden">{{ text.leftoversTable }}</caption>
          <thead>
            <tr>
              <th v-for="column in columns()" :key="column" scope="col">{{ column }}</th>
              <th scope="col">{{ text.actionsColumn }}</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="{ name, worktree, readAt } in worktrees" :key="`${name}/${worktree.path}`">
              <th scope="row">{{ text.leftoverWorktree }}</th>
              <td v-if="showEnvironment"><a :href="href('environments', name)">{{ name }}</a></td>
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
                  :action="() => removing(() => client.removeWorktree(name, worktree.path))"
                />
              </td>
            </tr>
            <tr v-for="{ name, route } in routes" :key="`${name}/${route.host}`">
              <th scope="row">{{ text.leftoverRoute }}</th>
              <td v-if="showEnvironment"><a :href="href('environments', name)">{{ name }}</a></td>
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
                    :action="() => removing(() => client.removeRoute(name, route.host!))"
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
