<script setup lang="ts">
// What only the operator decides on a remote environment: the passphrase of their key is asked
// here, given once, and forgotten whatever the answer.
import {
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogOverlay,
  DialogPortal,
  DialogRoot,
  DialogTitle,
} from "reka-ui";
import { nextTick, onUnmounted, ref, shallowRef, useId, useTemplateRef } from "vue";

import { CommandFailure, explain, type Explained } from "../failure";
import { approvalText, text } from "../strings";
import BaseBanner from "./BaseBanner.vue";
import BaseButton from "./BaseButton.vue";
import FormField from "./FormField.vue";
import TextInput from "./TextInput.vue";

const props = defineProps<{
  title: string;
  lead: string;
  /** What the confirming button says. */
  label: string;
  /** What opens the key; `none`: this workstation, which has one account. */
  unlock: "passphrase" | "agent" | "none";
  help: string;
  /** Why nothing can be sent yet. */
  held?: string | null;
  /** It takes something away. */
  danger?: boolean;
  action: (passphrase: string | undefined) => Promise<void>;
}>();
const emit = defineEmits<{ close: [] }>();

const id = useId();
const passphraseField = useTemplateRef<{ focus(): void }>("passphrase-field");
const passphrase = ref("");
const busy = ref(false);
const failure = shallowRef<Explained | null>(null);
/** The field itself is wrong, or missing. */
const wrong = ref(false);

const opener = document.activeElement;
/** The button that opened it may be gone with what was approved: the title of the page instead. */
function leave(event: Event): void {
  event.preventDefault();
  const to = opener?.isConnected && opener !== document.body ? opener : document.querySelector("main h1");
  (to as HTMLElement | null)?.focus();
}

onUnmounted(() => (passphrase.value = ""));

async function submit(): Promise<void> {
  if (busy.value || props.held) return;
  failure.value = null;
  wrong.value = props.unlock === "passphrase" && passphrase.value === "";
  if (wrong.value) {
    failure.value = { text: approvalText.passphraseMissing, detail: null };
    passphraseField.value?.focus();
    return;
  }
  const given = props.unlock === "passphrase" ? passphrase.value : undefined;
  passphrase.value = "";
  busy.value = true;
  try {
    await props.action(given);
    emit("close");
  } catch (error) {
    failure.value = explain(error);
    wrong.value = error instanceof CommandFailure && error.code === "passphrase_refused";
    await nextTick();
    passphraseField.value?.focus();
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <!-- Once sent, it is not called back: the dialog stays until the answer. -->
  <DialogRoot :open="true" @update:open="(open) => open || busy || emit('close')">
    <DialogPortal>
      <DialogOverlay class="overlay" />
      <DialogContent class="dialog" @close-auto-focus="leave">
        <DialogTitle>{{ title }}</DialogTitle>
        <DialogDescription>{{ lead }}</DialogDescription>
        <slot />
        <form class="form" novalidate @submit.prevent="submit">
          <slot name="form" />
          <template v-if="unlock === 'passphrase'">
            <FormField :label="approvalText.passphrase" :hint="help" :describedby="failure ? `${id}-failure` : undefined" v-slot="field">
              <TextInput
                v-bind="field"
                ref="passphrase-field"
                v-model="passphrase"
                type="password"
                autocomplete="off"
                autocapitalize="off"
                spellcheck="false"
                required
                :readonly="busy"
                :aria-invalid="wrong"
              />
            </FormField>
          </template>
          <BaseBanner v-else-if="unlock === 'agent'" severity="info">
            <p><strong>{{ approvalText.agentTitle }}</strong> {{ approvalText.agentDetail }}</p>
          </BaseBanner>
          <p v-if="held" :id="`${id}-held`" class="detail">{{ held }}</p>
          <p v-if="failure" :id="`${id}-failure`" role="alert" class="reason">
            {{ failure.text }} <code v-if="failure.detail" lang="en">{{ failure.detail }}</code>
          </p>
          <p role="status" class="detail">{{ busy ? approvalText.sending : "" }}</p>
          <p class="dialog-actions">
            <DialogClose as-child><BaseButton :unavailable="busy">{{ text.cancel }}</BaseButton></DialogClose>
            <BaseButton
              type="submit"
              :look="danger ? 'danger' : 'primary'"
              :unavailable="busy || !!held"
              :aria-describedby="held ? `${id}-held` : undefined"
            >
              {{ label }}
            </BaseButton>
          </p>
        </form>
      </DialogContent>
    </DialogPortal>
  </DialogRoot>
</template>
