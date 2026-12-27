<script setup lang="ts">
// A dialog that changes one setting of an environment, from a button of its card.
import {
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogOverlay,
  DialogPortal,
  DialogRoot,
  DialogTitle,
  DialogTrigger,
} from "reka-ui";
import { computed, ref, useId } from "vue";

import { usePerform } from "../actions";
import { explain, type Explained } from "../failure";
import BaseButton from "./BaseButton.vue";
import TechnicalDetail from "./TechnicalDetail.vue";
import { envSettingsText, text } from "../strings";

const props = defineProps<{
  /** What the button says, and its accessible name, which contains it. */
  label: string;
  name: string;
  /** Why the setting cannot be changed now: the button stays reachable and says so. */
  blocked?: string;
  title: string;
  lead: string;
  submit: string;
  /** What is chosen, as one string: a refusal belongs to it. */
  choice: string;
  /** Nothing to send, or a refusal known before sending. */
  held: boolean;
  done: string;
  action: () => Promise<unknown>;
}>();
const emit = defineEmits<{ open: [] }>();

const reasonId = useId();
const perform = usePerform();
const open = ref(false);
const busy = ref(false);
const failure = ref<(Explained & { choice: string }) | null>(null);
/** The environment's refusal, shown while the choice it answered is still the one made. */
const refusal = computed(() => (failure.value?.choice === props.choice ? failure.value : null));

function toggle(wanted: boolean): void {
  open.value = wanted;
  failure.value = null;
  // Opening and closing both start again from what is in force: nothing typed is kept.
  emit("open");
}

async function send(): Promise<void> {
  if (busy.value || props.held) return;
  busy.value = true;
  failure.value = null;
  const { choice } = props;
  try {
    await perform(async () => void (await props.action()), props.done);
    toggle(false);
  } catch (error) {
    failure.value = { choice, ...explain(error) };
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <span class="action">
    <template v-if="blocked">
      <BaseButton look="ghost" unavailable :name="name" :aria-describedby="reasonId">{{ label }}</BaseButton>
      <span :id="reasonId" class="detail">{{ blocked }}</span>
    </template>
    <DialogRoot v-else :open="open" @update:open="toggle">
      <DialogTrigger as-child><BaseButton look="ghost" :name="name">{{ label }}</BaseButton></DialogTrigger>
      <DialogPortal>
        <DialogOverlay class="overlay" />
        <DialogContent class="dialog form-dialog">
          <DialogTitle>{{ title }}</DialogTitle>
          <DialogDescription>{{ lead }}</DialogDescription>
          <form class="form" novalidate @submit.prevent="send">
            <slot />
            <p v-if="refusal" role="alert" class="reason">{{ refusal.text }}</p>
            <p v-if="refusal?.detail"><TechnicalDetail :words="refusal.detail" /></p>
            <p role="status" class="detail">{{ busy ? envSettingsText.sending : "" }}</p>
            <p class="dialog-actions">
              <DialogClose as-child><BaseButton>{{ text.cancel }}</BaseButton></DialogClose>
              <BaseButton type="submit" look="primary" :unavailable="held || busy">{{ submit }}</BaseButton>
            </p>
          </form>
        </DialogContent>
      </DialogPortal>
    </DialogRoot>
  </span>
</template>
