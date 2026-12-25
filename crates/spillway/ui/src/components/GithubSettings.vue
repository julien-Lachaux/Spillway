<script setup lang="ts">
import { onMounted, ref } from "vue";

import type { DataClient } from "../data/client";
import { href } from "../route";
import { text } from "../strings";
import ActionButton from "./ActionButton.vue";

const props = defineProps<{ client: DataClient }>();

/** `undefined`: not known yet. */
const login = ref<string | null | undefined>(undefined);
const failure = ref<string | null>(null);
const unlinked = ref(false);

async function unlink(): Promise<void> {
  await props.client.unlinkGithub();
  login.value = null;
  failure.value = null;
  unlinked.value = true;
}

onMounted(async () => {
  try {
    login.value = await props.client.githubStatus();
  } catch (error) {
    failure.value = error instanceof Error ? error.message : String(error);
  }
});
</script>

<template>
  <p role="status">
    <template v-if="login">{{ text.githubLinked(login) }}</template>
    <template v-else-if="login === null">{{ text.githubFirst }}</template>
    <template v-else-if="!failure">{{ text.githubChecking }}</template>
  </p>
  <p v-if="failure" role="alert" class="reason">{{ text.actionFailed(failure) }}</p>
  <p v-if="unlinked" class="detail">{{ text.revoke }}</p>
  <p><a class="btn primary" :href="href('link-github')">{{ text.linkGithub }}</a></p>
  <!-- Offered for a link that no longer works too: this is how it is erased. -->
  <p v-if="login || failure">
    <ActionButton
      :label="text.unlinkGithub"
      tone="danger"
      :done="text.unlinked"
      :confirm="{ title: text.unlinkTitle, detail: text.unlinkDetail }"
      :action="unlink"
    />
  </p>
</template>
