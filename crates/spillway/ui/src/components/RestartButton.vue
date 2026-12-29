<script setup lang="ts">
// The contract has no restart: `workspace.up` again, for the same branch.
import { computed, ref, watch } from "vue";

import { useWatch } from "../actions";

import type { DataClient } from "../data/client";
import type { Workspace } from "../data/types";
import { text } from "../strings";
import ActionButton from "./ActionButton.vue";

const props = defineProps<{ client: DataClient; environment: string; workspace: Workspace }>();

/** The button stays while the start it asked for is in progress: it holds the focus. */
const asked = ref<"failed" | "stopped" | null>(null);
watch(
  () => props.workspace.state,
  (state) => state === "running" && (asked.value = null),
);
const offered = computed(
  () =>
    props.workspace.state === "failed" ||
    props.workspace.state === "stopped" ||
    // A running application may have read its files before the last change: it can start again.
    (props.workspace.state === "running" && props.workspace.url !== null) ||
    (asked.value !== null && props.workspace.state === "starting"),
);
const failed = computed(() =>
  props.workspace.state === "starting" ? asked.value === "failed" : props.workspace.state === "failed",
);
const watching = useWatch();

async function start(): Promise<void> {
  const { project, branch } = props.workspace;
  asked.value = failed.value ? "failed" : "stopped";
  await watching(() => props.client.startWorkspace({ environment: props.environment, project, branch }));
}
</script>

<template>
  <ActionButton
    v-if="offered"
    :label="failed ? text.relaunch : text.restart"
    :name="failed ? text.relaunchName(workspace.slug) : text.restartName(workspace.slug)"
    :done="text.restarted(workspace.slug)"
    :action="start"
  />
</template>
