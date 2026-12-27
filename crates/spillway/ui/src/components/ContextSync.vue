<script setup lang="ts">
// Clones the shared context of a group on one environment, or updates it. The forge may want the
// deploy key first: it is shown, to be added by hand, and the same button goes on.
import { ref } from "vue";

import { usePerform } from "../actions";
import type { DataClient } from "../data/client";
import type { ContextKey } from "../data/types";
import { explain, type Explained } from "../failure";
import { groupText, text } from "../strings";
import BaseButton from "./BaseButton.vue";
import CopyButton from "./CopyButton.vue";
import FailureNote from "./FailureNote.vue";

const props = defineProps<{ client: DataClient; environment: string; group: string; context: string; cloned: boolean }>();

const busy = ref(false);
const key = ref<ContextKey | null>(null);
/** The key was already shown when it was refused again. */
const refused = ref(false);
/** Done here, since this component is shown. */
const done = ref(false);
const failure = ref<Explained | null>(null);
const perform = usePerform();

async function sync(): Promise<void> {
  if (busy.value) return;
  busy.value = true;
  failure.value = null;
  refused.value = false;
  done.value = false;
  const shown = key.value !== null;
  try {
    await perform(async () => {
      key.value = await props.client.syncGroup(props.environment, props.group, props.context);
    }, "");
    refused.value = shown && key.value !== null;
    done.value = key.value === null;
  } catch (error) {
    failure.value = explain(error);
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <div v-if="key" class="context-key">
    <p>{{ groupText.addKey }}</p>
    <dl>
      <dt>{{ groupText.keyPage }}</dt>
      <dd><code>{{ key.page }}</code> <CopyButton :value="key.page" :label="text.copyValue(key.page)" /></dd>
      <dt>{{ groupText.keyTitle }}</dt>
      <dd>{{ key.title }}</dd>
      <dt>{{ groupText.publicKey }}</dt>
      <dd><code>{{ key.public_key }}</code> <CopyButton :value="key.public_key" :label="text.copyValue(groupText.publicKey)" /></dd>
      <dt>{{ groupText.keyFingerprint }}</dt>
      <dd class="mono">{{ key.fingerprint }}</dd>
    </dl>
  </div>
  <span class="action">
    <BaseButton
      :name="key ? undefined : cloned ? groupText.updateName(environment) : groupText.cloneName(environment)"
      :unavailable="busy"
      @click="sync"
    >{{ key ? groupText.keyAdded : cloned ? groupText.update : groupText.clone }}</BaseButton>
    <span role="status" class="detail">{{ busy ? groupText.syncing : done ? groupText.synced(environment) : "" }}</span>
    <span v-if="refused" role="alert" class="reason">{{ groupText.keyRefused }}</span>
    <FailureNote v-if="failure" :failure="failure" />
  </span>
</template>
