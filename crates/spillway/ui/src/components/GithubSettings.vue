<script setup lang="ts">
import { onMounted, ref } from "vue";

import type { DataClient } from "../data/client";
import { useGithubSetup } from "../github-setup";
import { settingsText, text } from "../strings";
import ActionButton from "./ActionButton.vue";
import GithubApp from "./GithubApp.vue";

const props = defineProps<{ client: DataClient }>();

const setup = useGithubSetup(props.client);
const { login, failure } = setup;
const unlinked = ref(false);

async function unlink(): Promise<void> {
  await props.client.unlinkGithub();
  await setup.refresh();
  unlinked.value = true;
}

onMounted(setup.refresh);
</script>

<template>
  <div role="status">
    <p v-if="login === undefined">{{ text.githubChecking }}</p>
    <div v-else-if="login === null && !failure" class="banner" data-severity="warning">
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
  <p v-if="unlinked && !login" class="detail">{{ text.revoke }}</p>
  <!-- Offered for a link that no longer works too: this is how it is erased. -->
  <p v-if="login || failure" class="actions">
    <ActionButton
      :label="text.unlinkGithub"
      tone="danger"
      :done="text.unlinked"
      :confirm="{ title: text.unlinkTitle, detail: text.unlinkDetail }"
      :action="unlink"
    />
  </p>
  <GithubApp :client="client" heading="h3" :setup="setup" />
  <p class="detail">{{ settingsText.deployKeys }}</p>
</template>
