<script setup lang="ts">
// The contract has no restart: `workspace.up` again, for the same branch.
import { computed } from "vue";

import type { DataClient } from "../data/client";
import type { Workspace } from "../data/types";
import { text } from "../strings";
import ActionButton from "./ActionButton.vue";

const props = defineProps<{ client: DataClient; environment: string; workspace: Workspace }>();

const failed = computed(() => props.workspace.state === "failed");

async function start(): Promise<void> {
  const { project, branch } = props.workspace;
  await props.client.startWorkspace({ environment: props.environment, project, branch });
}
</script>

<template>
  <ActionButton
    v-if="workspace.state === 'failed' || workspace.state === 'stopped'"
    :label="failed ? text.relaunch : text.restart"
    :name="failed ? text.relaunchName(workspace.slug) : text.restartName(workspace.slug)"
    :done="text.restarted(workspace.slug)"
    :action="start"
  />
</template>
