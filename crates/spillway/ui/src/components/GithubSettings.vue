<script setup lang="ts">
import { computed, onMounted, ref } from "vue";

import { usePerform } from "../actions";
import type { DataClient } from "../data/client";
import { shortTime } from "../format";
import { judge, useGithubSetup } from "../github-setup";
import { githubSetupText, settingsText, text } from "../strings";
import ActionButton from "./ActionButton.vue";
import BaseBanner from "./BaseBanner.vue";
import BaseButton from "./BaseButton.vue";
import BaseCard from "./BaseCard.vue";
import GithubApp from "./GithubApp.vue";
import StatePill from "./StatePill.vue";

const props = defineProps<{ client: DataClient }>();

const setup = useGithubSetup(props.client);
const { login, access, failure, linkFailure, checkedAt } = setup;
const perform = usePerform();
const unlinked = ref(false);
const checking = ref(false);
/** The last account GitHub gave: a check that fails does not take it off the screen. */
const account = ref<string | null>(null);

const state = computed(() =>
  !linkFailure.value ? "valid" : linkFailure.value.code === "github_link_lost" ? "lost" : "unknown",
);
const severity = { valid: "ok", lost: "danger", unknown: "warning" } as const;
/** `null` while GitHub has not said what the app may do. */
const permissions = computed(() => {
  if (!login.value || failure.value) return null;
  const problem = judge(access.value);
  // GitHub may not say whether the app creates repositories: then it is not claimed.
  if (!problem) return access.value.some((one) => one.creates) ? settingsText.permissionsGiven : settingsText.permissionsUnsure;
  return githubSetupText.problem(problem);
});

async function refresh(): Promise<void> {
  await setup.refresh();
  if (!linkFailure.value) account.value = login.value ?? null;
}

async function check(): Promise<void> {
  if (checking.value) return;
  checking.value = true;
  try {
    await refresh();
    // A failure is said once, with the setup below.
    if (login.value && !linkFailure.value) await perform(async () => {}, settingsText.linkValid);
  } finally {
    checking.value = false;
  }
}

async function unlink(): Promise<void> {
  await props.client.unlinkGithub();
  await refresh();
  unlinked.value = true;
}

onMounted(refresh);
</script>

<template>
  <div role="status">
    <p v-if="login === undefined">{{ text.githubChecking }}</p>
    <BaseBanner v-else-if="login === null && !linkFailure" severity="warning">
      <p><strong>{{ text.githubFirst }}</strong> {{ settingsText.githubFirstWhy }}</p>
    </BaseBanner>
  </div>
  <!-- Shown for a link that no longer works too: this is where it is erased. -->
  <BaseCard v-if="login || linkFailure" as="div" class="narrow">
    <dl class="pairs">
      <template v-if="account">
        <dt>{{ settingsText.linkedAccount }}</dt>
        <dd class="mono">{{ account }}</dd>
      </template>
      <dt>{{ settingsText.linkState }}</dt>
      <dd>
        <span role="status">
          <template v-if="checking">{{ text.githubChecking }}</template>
          <template v-else>
            <StatePill :severity="severity[state]">{{ settingsText.linkStates[state] }}</StatePill>
            <template v-if="state === 'valid' && checkedAt">{{ " " }}<span class="detail">{{ settingsText.linkCheckedAt(shortTime(checkedAt)) }}</span></template>
          </template>
        </span>
      </dd>
      <template v-if="permissions">
        <dt>{{ settingsText.permissions }}</dt>
        <dd>{{ permissions }}</dd>
      </template>
      <dt>{{ settingsText.token }}</dt>
      <dd>{{ settingsText.tokenKept }}</dd>
    </dl>
    <p class="actions">
      <BaseButton :unavailable="checking" @click="check">{{ settingsText.checkLink }}</BaseButton>
      <ActionButton
        :label="text.unlinkGithub"
        tone="danger"
        :done="text.unlinked"
        :confirm="{ title: text.unlinkTitle, detail: text.unlinkDetail }"
        :action="unlink"
      />
    </p>
  </BaseCard>
  <p v-if="unlinked && !login" class="detail">{{ text.revoke }}</p>
  <GithubApp :client="client" heading="h3" :setup="setup" />
  <p class="detail">{{ settingsText.deployKeys }}</p>
</template>
