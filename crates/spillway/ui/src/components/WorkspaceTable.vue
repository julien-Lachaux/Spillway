<script setup lang="ts">
import type { Workspace, Worktree } from "../data/types";
import { dateTime } from "../format";
import { href } from "../route";
import { text, workspaceState } from "../strings";
import { webLink } from "../url";
import CopyButton from "./CopyButton.vue";
import WorkStatus from "./WorkStatus.vue";

export interface WorkspaceRow {
  environment: string;
  /** The data is the last known one. */
  stale: boolean;
  workspace: Workspace;
  worktree?: Worktree;
  /** Set when the worktree is the last known one. */
  readAt?: string | null;
}

defineProps<{ caption: string; rows: WorkspaceRow[]; showEnvironment?: boolean }>();
</script>

<template>
  <!-- Focusable so that the keyboard can scroll it when it is wider than the window. -->
  <div class="scroll" role="region" tabindex="0" :aria-label="caption">
    <table>
      <caption class="visually-hidden">{{ caption }}</caption>
      <thead>
        <tr>
          <template v-for="(column, index) in text.columns" :key="column">
            <th scope="col">{{ column }}</th>
            <th v-if="index === 0 && showEnvironment" scope="col">{{ text.environmentColumn }}</th>
          </template>
        </tr>
      </thead>
      <tbody>
        <tr v-for="{ environment, stale, workspace, worktree, readAt } in rows" :key="`${environment}/${workspace.slug}`">
          <th scope="row">
            <a :href="href('workspaces', `${environment}/${workspace.slug}`)">{{ workspace.slug }}</a>
          </th>
          <td v-if="showEnvironment">
            <a :href="href('environments', environment)">{{ environment }}</a>
            <span v-if="stale" class="detail stale">{{ text.stale }}</span>
          </td>
          <td>{{ workspace.project }}</td>
          <td>{{ workspace.branch }}</td>
          <td>
            <span class="badge" :data-state="workspace.state">{{ workspaceState[workspace.state] }}</span>
            <span class="detail">
              {{ text.containers(workspace.containers.running, workspace.containers.total) }}
            </span>
            <span v-if="workspace.error" class="detail error">{{ workspace.error.message }}</span>
          </td>
          <td>
            <code>{{ workspace.worktree }}</code>
            <WorkStatus v-if="worktree" :worktree="worktree" />
            <span v-if="worktree && readAt" class="detail stale">{{ text.readOn(dateTime(readAt)) }}</span>
          </td>
          <td>
            <span v-if="workspace.url === null" class="detail">{{ text.noUrl }}</span>
            <template v-else>
              <a v-if="webLink(workspace.url)" :href="workspace.url" target="_blank" rel="noreferrer">{{ workspace.url }}</a>
              <span v-else>{{ workspace.url }}</span>
              <CopyButton :value="workspace.url" />
            </template>
          </td>
          <td>
            <time :datetime="workspace.created_at">{{ dateTime(workspace.created_at) }}</time>
            <span class="detail">{{ workspace.created_by }}</span>
          </td>
        </tr>
      </tbody>
    </table>
  </div>
</template>
