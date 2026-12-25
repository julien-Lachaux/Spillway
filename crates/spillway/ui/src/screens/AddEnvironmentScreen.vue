<script setup lang="ts">
import { reactive, ref, useId, watch } from "vue";

import { usePerform } from "../actions";
import type { DataClient } from "../data/client";
import type { OfferedEnvironment } from "../data/types";
import { href } from "../route";
import { text } from "../strings";

const props = defineProps<{ client: DataClient }>();

const form = reactive({ name: "", address: "" });
const offered = ref<OfferedEnvironment | null>(null);
/** The operator says the fingerprint is the machine's: never ticked for them. */
const confirmed = ref(false);
const busy = ref(false);
const status = ref("");
const failure = ref<string | null>(null);
const id = useId();
const perform = usePerform();

/** What was shown belongs to what was typed then. */
watch(form, () => {
  offered.value = null;
  confirmed.value = false;
  status.value = "";
  failure.value = null;
});

async function attempt(during: string, call: () => Promise<void>): Promise<void> {
  if (busy.value) return;
  busy.value = true;
  failure.value = null;
  status.value = during;
  try {
    await call();
  } catch (error) {
    status.value = "";
    failure.value = error instanceof Error ? error.message : String(error);
  } finally {
    busy.value = false;
  }
}

function test(): Promise<void> {
  offered.value = null;
  confirmed.value = false;
  const asked = { ...form };
  return attempt(text.connecting, async () => {
    const found = await props.client.probeEnvironment(asked.name, asked.address);
    // The fields changed meanwhile: this answer is about another machine.
    if (asked.name !== form.name || asked.address !== form.address) return;
    offered.value = found;
    status.value = text.connected(found.version);
  });
}

async function add(): Promise<void> {
  const shown = offered.value;
  if (!shown) return;
  if (!confirmed.value) {
    status.value = text.confirmFirst;
    return;
  }
  await attempt(text.adding, async () => {
    try {
      await perform(
        async () => void (await props.client.addEnvironment(shown.name, shown.address, shown.fingerprint)),
        text.environmentAdded(shown.name),
      );
    } catch (error) {
      // What was confirmed no longer holds: it is to be tested and confirmed again.
      offered.value = null;
      confirmed.value = false;
      throw error;
    }
    location.hash = href("environments", shown.name);
  });
}
</script>

<template>
  <p><a :href="href('environments')">{{ text.backToList }}</a></p>
  <form class="form" @submit.prevent="test">
    <label :for="`${id}-name`">{{ text.environmentName }}</label>
    <input :id="`${id}-name`" v-model.trim="form.name" type="text" required maxlength="63" autocomplete="off" spellcheck="false" />

    <label :for="`${id}-address`">{{ text.environmentAddress }}</label>
    <input :id="`${id}-address`" v-model.trim="form.address" type="text" required maxlength="255" autocomplete="off" spellcheck="false" :aria-describedby="`${id}-key`" />
    <p :id="`${id}-key`" class="detail">{{ text.keyOnly }}</p>

    <p><button type="submit" :aria-disabled="busy">{{ text.testConnection }}</button></p>
  </form>
  <p role="status">{{ status }}</p>
  <p v-if="failure" role="alert" class="reason">{{ text.actionFailed(failure) }}</p>

  <form v-if="offered" class="form" @submit.prevent="add">
    <dl>
      <dt>{{ text.fingerprint }}</dt>
      <dd class="mono">{{ offered.fingerprint }}</dd>
    </dl>
    <p class="detail">{{ text.howToCheck }}</p>
    <p v-if="offered.blocked" class="reason">{{ text.blockedAfter(offered.blocked) }}</p>
    <label class="check">
      <input v-model="confirmed" type="checkbox" />
      {{ text.confirmFingerprint }}
    </label>
    <p><button type="submit" class="primary" :aria-disabled="busy || !confirmed">{{ offered.blocked ? text.addAnyway : text.add }}</button></p>
  </form>
</template>
