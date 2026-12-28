<script setup lang="ts">
// Opening changes nothing: the data is not read again.
import { computed, ref, useId } from "vue";

import BaseButton from "./BaseButton.vue";
import FailureNote from "./FailureNote.vue";
import { explain, type Explained } from "../failure";
import type { DataClient } from "../data/client";
import type { Workspace } from "../data/types";
import { text } from "../strings";

const props = defineProps<{
  client: DataClient;
  environment: string;
  workspace: Workspace;
  /** In a row: why it cannot open is the button's tooltip, and said on click. */
  compact?: boolean;
  /** Where the button has room to say what it opens, with its accessible name. */
  wording?: { label: string; name: string };
  /** The main button of its screen. */
  main?: boolean;
}>();

const blocked = computed(() => {
  if (props.workspace.url === null) return text.nothingToOpen;
  return props.workspace.state === "running" ? null : text.notRunning;
});
const reasonId = useId();
const status = ref("");
const failure = ref<Explained | null>(null);

/** The button that is not available gives no click: this one is heard before it. */
function sayWhy(): void {
  if (props.compact && blocked.value) status.value = blocked.value;
}

async function open(): Promise<void> {
  status.value = "";
  failure.value = null;
  try {
    await props.client.openWorkspace(props.environment, props.workspace.slug);
    status.value = text.openAsked;
  } catch (error) {
    failure.value = explain(error);
  }
}
</script>

<template>
  <span class="action">
    <BaseButton
      :look="main ? 'primary' : undefined"
      :name="wording?.name ?? text.openName(workspace.slug)"
      :unavailable="blocked !== null"
      :aria-describedby="blocked ? reasonId : undefined"
      :title="compact ? (blocked ?? undefined) : undefined"
      @click.capture="sayWhy"
      @click="open"
    >{{ wording?.label ?? text.open }}<span aria-hidden="true"> ↗</span></BaseButton>
    <span v-if="blocked" :id="reasonId" :class="compact ? 'visually-hidden' : 'detail'">{{ blocked }}</span>
    <span role="status" class="detail">{{ status }}</span>
    <FailureNote v-if="failure" :failure="failure" />
  </span>
</template>
