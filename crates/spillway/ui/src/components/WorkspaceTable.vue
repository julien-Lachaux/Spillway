<script setup lang="ts">
import { computed } from "vue";

import type { DataClient } from "../data/client";
import type { Workspace, Worktree } from "../data/types";
import { workspaceReason } from "../failure";
import { dateTime, shortTime } from "../format";
import { href } from "../route";
import { overviewText, text, workspaceState } from "../strings";
import { webLink } from "../url";
import ActionButton from "./ActionButton.vue";
import CopyButton from "./CopyButton.vue";
import OpenButton from "./OpenButton.vue";
import RestartButton from "./RestartButton.vue";
import RowMenu from "./RowMenu.vue";
import WorkStatus from "./WorkStatus.vue";

export interface WorkspaceRow {
  environment: string;
  /** The data is the last known one. */
  stale: boolean;
  /** When a stale environment last answered. */
  seenAt?: string | null;
  workspace: Workspace;
  worktree?: Worktree;
  /** Set when the worktree is the last known one. */
  readAt?: string | null;
}

const props = defineProps<{
  client: DataClient;
  caption: string;
  rows: WorkspaceRow[];
  showEnvironment?: boolean;
}>();

/** Shown where the worktrees are read. */
const showWorktree = computed(() => props.rows.some((row) => row.worktree));
const creator = (by: string) => (by === "operator" ? text.byOperator : text.byAgent(by));
const short = (url: string) => url.replace(/^https?:\/\//, "").replace(/\/$/, "");
</script>

<template>
  <!-- Focusable so that the keyboard can scroll it when it is wider than the window. -->
  <div class="scroll" role="region" tabindex="0" :aria-label="caption">
    <table>
      <caption class="visually-hidden">{{ caption }}</caption>
      <thead>
        <tr>
          <th scope="col">{{ text.columns.workspace }}</th>
          <th v-if="showEnvironment" scope="col">{{ text.environmentColumn }}</th>
          <th scope="col">{{ text.columns.state }}</th>
          <th scope="col">{{ text.columns.url }}</th>
          <th v-if="showWorktree" scope="col">{{ text.columns.worktree }}</th>
          <th scope="col">{{ text.columns.created }}</th>
          <th scope="col"><span class="visually-hidden">{{ text.actionsColumn }}</span></th>
        </tr>
      </thead>
      <tbody>
        <tr v-for="{ environment, stale, seenAt, workspace, worktree, readAt } in rows" :key="`${environment}/${workspace.slug}`" :class="{ 'is-stale': stale }">
          <th scope="row">
            <a class="mono" :href="href('workspaces', `${environment}/${workspace.slug}`)">{{ workspace.branch }}</a>
            <span class="detail">{{ workspace.project }}</span>
          </th>
          <td v-if="showEnvironment">
            <a :href="href('environments', environment)">{{ environment }}</a>
            <span v-if="stale" class="stale-tag">{{ seenAt ? overviewText.staleAt(shortTime(seenAt)) : text.stale }}</span>
          </td>
          <td>
            <span class="badge" :data-state="workspace.state">{{ workspaceState[workspace.state] }}</span>
            <span v-if="workspace.error" class="detail error">{{ workspaceReason(workspace.error.code) }}</span>
          </td>
          <td class="url">
            <span v-if="workspace.url === null" class="detail">{{ text.noUrl }}</span>
            <span v-else class="url-line">
              <a v-if="webLink(workspace.url)" class="mono short" :href="workspace.url" :title="workspace.url" target="_blank" rel="noreferrer">{{ short(workspace.url) }}</a>
              <span v-else class="mono short" :title="workspace.url">{{ workspace.url }}</span>
              <CopyButton :value="workspace.url" />
            </span>
          </td>
          <td v-if="showWorktree" class="worktree">
            <WorkStatus v-if="worktree" :worktree="worktree" />
            <span v-if="worktree && readAt" class="detail stale">{{ text.readOn(dateTime(readAt)) }}</span>
          </td>
          <td>
            <time :datetime="workspace.created_at" :title="dateTime(workspace.created_at)">{{ shortTime(workspace.created_at) }}</time>
            <span class="detail">{{ creator(workspace.created_by) }}</span>
          </td>
          <td class="row-actions">
            <span v-if="stale" class="detail">{{ text.noActionStale }}</span>
            <div v-else class="row-buttons">
              <OpenButton :client="client" :environment="environment" :workspace="workspace" compact />
              <RowMenu :label="text.moreActions(workspace.slug)">
                <a
                  :href="href('workspaces', `${environment}/${workspace.slug}`, 'logs')"
                  :aria-label="text.workspaceLogName(workspace.slug)"
                  >{{ text.workspaceLog }}</a
                >
                <RestartButton :client="client" :environment="environment" :workspace="workspace" />
                <ActionButton
                  :label="text.removeLeftover"
                  :name="text.deleteName(workspace.slug)"
                  :done="text.removed(workspace.slug)"
                  :confirm="{ title: text.removeTitle(workspace.slug), detail: text.removeDetail }"
                  hold
                  :action="() => client.workspaceDown(environment, workspace.slug)"
                />
              </RowMenu>
            </div>
          </td>
        </tr>
      </tbody>
    </table>
  </div>
</template>
