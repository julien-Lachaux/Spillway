<script setup lang="ts">
import {
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogOverlay,
  AlertDialogPortal,
  AlertDialogRoot,
  AlertDialogTitle,
  AlertDialogTrigger,
} from "reka-ui";
import { ref } from "vue";

import { usePerform } from "../actions";
import { text } from "../strings";

const props = defineProps<{
  label: string;
  done: string;
  action: () => Promise<void>;
  /** Asked before an action that removes or stops something. */
  confirm?: { title: string; detail: string };
}>();

const perform = usePerform();
const busy = ref(false);
const failure = ref<string | null>(null);

async function run(): Promise<void> {
  if (busy.value) return;
  busy.value = true;
  failure.value = null;
  try {
    await perform(props.action, props.done);
  } catch (error) {
    failure.value = error instanceof Error ? error.message : String(error);
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <span class="action">
    <AlertDialogRoot v-if="confirm">
      <AlertDialogTrigger type="button" :aria-disabled="busy">{{ label }}</AlertDialogTrigger>
      <AlertDialogPortal>
        <AlertDialogOverlay class="overlay" />
        <AlertDialogContent class="dialog">
          <AlertDialogTitle>{{ confirm.title }}</AlertDialogTitle>
          <AlertDialogDescription>{{ confirm.detail }}</AlertDialogDescription>
          <p class="dialog-actions">
            <AlertDialogCancel type="button">{{ text.cancel }}</AlertDialogCancel>
            <AlertDialogAction type="button" @click="run">{{ label }}</AlertDialogAction>
          </p>
        </AlertDialogContent>
      </AlertDialogPortal>
    </AlertDialogRoot>
    <button v-else type="button" :aria-disabled="busy" @click="run">{{ label }}</button>
    <span v-if="failure" role="alert" class="reason">{{ text.actionFailed(failure) }}</span>
  </span>
</template>
