<script setup lang="ts">
import { computed } from "vue";

import { useRemoval } from "../approvals";
import type { DataClient } from "../data/client";
import type { Workspace, Worktree } from "../data/types";
import { workspaceReason } from "../failure";
import { dateTime, shortTime } from "../format";
import { useGithub } from "../github";
import { href } from "../route";
import { addressText, branchText, overviewText, text, workspaceState } from "../strings";
import ActionButton from "./ActionButton.vue";
import AddressLink from "./AddressLink.vue";
import BranchLink from "./BranchLink.vue";
import CopyButton from "./CopyButton.vue";
import PullRequestLink from "./PullRequestLink.vue";
import DataTable, { type Column } from "./DataTable.vue";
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
const github = useGithub();
const requests = computed(() =>
  props.rows.map((row) => github.workspace(row.environment, row.workspace.slug)?.pull_request ?? null),
);
const showRequest = computed(() => requests.value.some(Boolean));
/** Shown where the worktrees are read. */
const showWorktree = computed(() => props.rows.some((row) => row.worktree));
const columns = computed<Column[]>(() => [
  text.columns.workspace,
  ...(props.showEnvironment ? [text.environmentColumn] : []),
  text.columns.state,
  text.columns.url,
  ...(showWorktree.value ? [text.columns.worktree] : []),
  ...(showRequest.value ? [branchText.column] : []),
  text.columns.created,
  { name: text.actionsColumn, hidden: true, class: "row-actions" },
]);
const creator = (by: string) => (by === "operator" ? text.byOperator : text.byAgent(by));
</script>

<template>
  <!-- Focusable so that the keyboard can scroll it when it is wider than the window. -->
  <DataTable class="workspaces" :class="{ requests: showRequest }" :caption="caption" :columns="columns">
    <tr v-for="({ environment, stale, seenAt, workspace, worktree, readAt }, index) in rows" :key="`${environment}/${workspace.slug}`" :class="{ 'is-stale': stale }">
      <th scope="row">
        <a class="mono" :href="href('workspaces', `${environment}/${workspace.slug}`)">{{ workspace.branch }}</a>
        <span class="detail">
          {{ workspace.project }}
          <BranchLink beside :branch="workspace.branch" v-bind="github.branch(environment, workspace.project, workspace.slug)" />
        </span>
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
        <AddressLink v-else :url="workspace.url" short no-copy />
      </td>
      <td v-if="showWorktree" class="worktree">
        <WorkStatus v-if="worktree" :worktree="worktree" />
        <span v-if="worktree && readAt" class="detail stale">{{ text.readOn(dateTime(readAt)) }}</span>
      </td>
      <td v-if="showRequest">
        <PullRequestLink
          v-if="requests[index]"
          :repository="github.repository(environment, workspace.project)"
          :request="requests[index]"
        />
        <span v-else class="detail">{{ branchText.noRequest }}</span>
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
            <CopyButton v-if="workspace.url" :value="workspace.url" :words="addressText.copy" />
            <RestartButton :client="client" :environment="environment" :workspace="workspace" />
            <ActionButton
              :label="text.removeLeftover"
              :name="text.deleteName(workspace.slug)"
              :done="text.removed(workspace.slug)"
              :confirm="removal(environment, workspace.slug)"
              tone="danger"
              :action="() => client.workspaceDown(environment, workspace.slug)"
            />
          </RowMenu>
        </div>
      </td>
    </tr>
  </DataTable>
</template>

<style scoped>
/* In a window too narrow for the table, the actions stay at its right edge while the rest scrolls
   under them. What takes the focus is scrolled clear of them. Not while the focus is in the actions:
   they are already in sight, and with a padding WebKit scrolls the table towards the place they had
   before being pinned, even with a negative scroll margin on them. */
.workspaces:not(:has(.row-actions:focus-within)) {
  scroll-padding-right: 11rem;
}

/* The column of the pull requests takes its room from the address, whose tooltip has it whole. */
.requests :deep(.address.short a) {
  max-width: 130px;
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
