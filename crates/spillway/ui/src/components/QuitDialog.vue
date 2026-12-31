<script setup lang="ts">
// Asked when Spillway is quit while tasks are under way, their agent started or not: none goes on unattended.
import {
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogOverlay,
  AlertDialogPortal,
  AlertDialogRoot,
  AlertDialogTitle,
} from "reka-ui";
import { ref, shallowRef } from "vue";

import type { DataClient } from "../data/client";
import { explain, type Explained } from "../failure";
import { quitText as words } from "../strings";
import BaseButton from "./BaseButton.vue";
import FailureNote from "./FailureNote.vue";

const props = defineProps<{ client: DataClient; tasks: string[] }>();
const emit = defineEmits<{ close: [] }>();

const busy = ref(false);
const failure = shallowRef<Explained | null>(null);

/** Once they could not be stopped, the operator may still quit: the window has no other way out. */
async function quit(): Promise<void> {
  if (busy.value) return;
  const stop = failure.value === null;
  busy.value = true;
  try {
    await props.client.quit(stop);
    emit("close");
  } catch (error) {
    failure.value = explain(error);
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <AlertDialogRoot :open="true" @update:open="(open) => open || busy || emit('close')">
    <AlertDialogPortal>
      <AlertDialogOverlay class="overlay" />
      <AlertDialogContent class="dialog">
        <AlertDialogTitle>{{ words.title(tasks.length) }}</AlertDialogTitle>
        <AlertDialogDescription>{{ words.detail(tasks.length) }}</AlertDialogDescription>
        <p><strong>{{ words.heading(tasks.length) }}</strong></p>
        <ul class="gone">
          <li v-for="(task, index) in tasks" :key="index">{{ task }}</li>
        </ul>
        <p class="detail">{{ words.finishDetail }}</p>
        <p class="detail">{{ words.stopDetail }}</p>
        <p role="status" class="detail">{{ busy ? words.stopping : "" }}</p>
        <FailureNote v-if="failure" :failure="failure" />
        <p class="dialog-actions">
          <AlertDialogCancel as-child><BaseButton :unavailable="busy">{{ words.finish }}</BaseButton></AlertDialogCancel>
          <BaseButton look="danger" :unavailable="busy" @click="quit">{{ failure ? words.anyway : words.stop }}</BaseButton>
        </p>
      </AlertDialogContent>
    </AlertDialogPortal>
  </AlertDialogRoot>
</template>
