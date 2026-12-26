<script setup lang="ts">
import { onMounted, ref } from "vue";

import type { DataClient } from "../data/client";
import { href } from "../route";
import ErrorHelp from "../documentation/ErrorHelp.vue";
import { settingsText, text } from "../strings";
import ActionButton from "./ActionButton.vue";
import GithubApp from "./GithubApp.vue";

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
  <p v-if="failure" role="alert" class="reason">{{ text.actionFailed(failure) }} <ErrorHelp :error="failure" /></p>
  <div role="status">
    <p v-if="login === undefined && !failure">{{ text.githubChecking }}</p>
    <div v-else-if="login === null" class="banner" data-severity="warning">
      <p><strong>{{ text.githubFirst }}</strong> {{ settingsText.githubFirstWhy }}</p>
    </div>
  </div>
  <div v-if="login" class="card narrow">
    <dl class="pairs">
      <dt>{{ settingsText.linkedAccount }}</dt>
      <dd class="mono">{{ login }}</dd>
      <dt>{{ settingsText.token }}</dt>
      <dd>{{ settingsText.tokenKept }}</dd>
    </dl>
  </div>
  <p v-if="unlinked" class="detail">{{ text.revoke }}</p>
  <p class="actions">
    <a v-if="login === null || failure" class="btn primary" :href="href('link-github')">{{ text.linkGithub }}</a>
    <!-- Offered for a link that no longer works too: this is how it is erased. -->
    <ActionButton
      v-if="login || failure"
      :label="text.unlinkGithub"
      tone="danger"
      :done="text.unlinked"
      :confirm="{ title: text.unlinkTitle, detail: text.unlinkDetail }"
      :action="unlink"
    />
  </p>
  <GithubApp :client="client" heading="h3" />
  <p class="detail">{{ settingsText.deployKeys }}</p>
</template>
