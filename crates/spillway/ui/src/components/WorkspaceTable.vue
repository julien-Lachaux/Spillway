<script setup lang="ts">
import type { Workspace } from "../data/types";
import { text, workspaceState } from "../strings";
import { webLink } from "../url";

defineProps<{ environment: string; workspaces: Workspace[] }>();
</script>

<template>
  <!-- Focusable so that the keyboard can scroll it when it is wider than the window. -->
  <div class="scroll" role="region" tabindex="0" :aria-label="text.caption(environment)">
    <table>
      <caption class="visually-hidden">{{ text.caption(environment) }}</caption>
      <thead>
        <tr>
          <th v-for="column in text.columns" :key="column" scope="col">{{ column }}</th>
        </tr>
      </thead>
      <tbody>
        <tr v-for="workspace in workspaces" :key="workspace.slug">
          <th scope="row">{{ workspace.slug }}</th>
          <td>{{ workspace.project }}</td>
          <td>{{ workspace.branch }}</td>
          <td>
            <span class="badge" :data-state="workspace.state">{{ workspaceState[workspace.state] }}</span>
            <span class="detail">
              {{ text.containers(workspace.containers.running, workspace.containers.total) }}
            </span>
            <span v-if="workspace.error" class="detail error">{{ workspace.error.message }}</span>
          </td>
          <td><code>{{ workspace.worktree }}</code></td>
          <td>
            <span v-if="workspace.url === null" class="detail">{{ text.noUrl }}</span>
            <a v-else-if="webLink(workspace.url)" :href="workspace.url" target="_blank" rel="noreferrer">
              {{ workspace.url }}
            </a>
            <span v-else>{{ workspace.url }}</span>
          </td>
        </tr>
      </tbody>
    </table>
  </div>
</template>
