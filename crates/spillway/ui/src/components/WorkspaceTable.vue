<script setup lang="ts">
import { computed } from "vue";

import { useRemoval } from "../approvals";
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
import StatePill from "./StatePill.vue";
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

const removal = useRemoval();
/** Shown where the worktrees are read. */
const showWorktree = computed(() => props.rows.some((row) => row.worktree));
const creator = (by: string) => (by === "operator" ? text.byOperator : text.byAgent(by));
const short = (url: string) => url.replace(/^https?:\/\//, "").replace(/\/$/, "");
</script>

<template>
  <!-- Focusable so that the keyboard can scroll it when it is wider than the window. -->
  <div class="scroll workspaces" role="region" tabindex="0" :aria-label="caption">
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
          <th scope="col" class="row-actions"><span class="visually-hidden">{{ text.actionsColumn }}</span></th>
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
            {{ " " }}
            <span v-if="stale" class="stale-tag">{{ seenAt ? overviewText.staleAt(shortTime(seenAt)) : text.stale }}</span>
          </td>
          <td>
            <StatePill :state="workspace.state">{{ workspaceState[workspace.state] }}</StatePill>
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
                  :confirm="removal(environment, workspace.slug)"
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

<style scoped>
/* In a window too narrow for the table, the actions stay at its right edge while the rest scrolls
   under them. What takes the focus is scrolled clear of them. Not while the focus is in the actions:
   they are already in sight, and with a padding WebKit scrolls the table towards the place they had
   before being pinned, even with a negative scroll margin on them. */
.workspaces:not(:has(.row-actions:focus-within)) {
  scroll-padding-right: 11rem;
}

.row-actions {
  position: sticky;
  right: 0;
  z-index: 1;
  background: var(--color-surface);
  box-shadow: -1px 0 var(--color-divider);
}

/* The tint of the hovered row, kept opaque: what scrolls under must not show through. */
tbody tr:hover > .row-actions {
  background: color-mix(in srgb, var(--color-paper) 2.5%, var(--color-surface));
}

/* A pinned cell is a layer of its own: the one whose menu is open goes over the next ones. */
td.row-actions:has(details[open]) {
  z-index: 2;
}
</style>
