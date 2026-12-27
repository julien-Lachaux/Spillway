<script setup lang="ts">
// A push stopped because the SSH key of this workstation needs its passphrase: it is asked here,
// then what was stopped is tried again. Nothing is shown for another failure.
import { nextTick, ref, useTemplateRef, watch } from "vue";

import type { DataClient } from "../data/client";
import type { Explained } from "../failure";
import { checksText, ownKeyText } from "../strings";
import BaseButton from "./BaseButton.vue";
import FormDialog from "./FormDialog.vue";
import WorkstationKey from "./WorkstationKey.vue";

const props = defineProps<{ client: DataClient; failure: Explained | null }>();
const emit = defineEmits<{ opened: [] }>();

const asking = ref(false);
const button = useTemplateRef("button");

async function focus(): Promise<void> {
  await nextTick();
  button.value?.focus();
}
/** It is the only way on: the focus goes there as soon as the push is refused. */
watch(() => props.failure, focus);

function back(): void {
  asking.value = false;
  void focus();
}
function opened(): void {
  asking.value = false;
  emit("opened");
}
</script>

<template>
  <template v-if="failure?.code === 'git_key_locked'">
    <BaseButton ref="button" look="primary" aria-haspopup="dialog" @click="asking = true">{{ checksText.openKey }}</BaseButton>
    <FormDialog v-if="asking" :title="ownKeyText.title.open" @close="back">
      <WorkstationKey :client="client" task="open" :file="failure.subject ?? null" titled @back="back" @done="opened" />
    </FormDialog>
  </template>
</template>
