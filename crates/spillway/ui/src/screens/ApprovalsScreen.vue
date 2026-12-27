<script setup lang="ts">
import { computed, ref, shallowRef } from "vue";

import { usePerform } from "../actions";
import { useSshAgent } from "../approvals";
import ApprovalCard from "../components/ApprovalCard.vue";
import BaseBanner from "../components/BaseBanner.vue";
import BaseButton from "../components/BaseButton.vue";
import BaseCard from "../components/BaseCard.vue";
import OperatorDialog from "../components/OperatorDialog.vue";
import PageHeader from "../components/PageHeader.vue";
import type { DataClient } from "../data/client";
import type { ApprovalResult, ToApprove } from "../data/types";
import { CommandFailure, explain } from "../failure";
import { useLoad } from "../load";
import { approvalText, text } from "../strings";

const props = defineProps<{ client: DataClient }>();

const perform = usePerform();
const sshAgent = useSshAgent();
/** One more after each batch: what waits is read again. */
const round = ref(0);
/** Not replaced by the readings the app makes by itself: what is approved is what was being read. */
const found = useLoad(() => (round.value, props.client.approvals()), { onlyWhenAsked: true });
/** What the open dialog is about: exactly what was on the screen when it opened. */
const batch = shallowRef<ToApprove[] | null>(null);
const failed = shallowRef<ApprovalResult["failed"]>([]);

const unlock = computed(() =>
  batch.value?.every((i) => i.environment === "local") ? "none" : sshAgent.value ? "agent" : "passphrase",
);

async function approve(passphrase: string | undefined): Promise<void> {
  const chosen = batch.value!.map(({ environment, project, command, fingerprint }) => ({
    environment,
    project,
    command,
    fingerprint,
  }));
  failed.value = [];
  let count = 0;
  await perform(
    async () => {
      const result = await props.client.approve(chosen, passphrase);
      count = result.approved.length;
      failed.value = result.failed;
    },
    () => (count ? approvalText.done(count) : ""),
  );
}

function close(): void {
  batch.value = null;
  // Also after a refusal: what changed since has to be read.
  round.value += 1;
}
</script>

<template>
  <PageHeader>
    <template #subtitle>{{ approvalText.about }}</template>
    <template v-if="found?.items.length" #actions>
      <BaseButton look="primary" @click="batch = found!.items">{{ approvalText.all(found.items.length) }}</BaseButton>
    </template>
  </PageHeader>
  <BaseBanner v-if="failed.length" role="alert">
    <p><strong>{{ approvalText.failedTitle }}</strong></p>
    <ul>
      <li v-for="one in failed" :key="one.environment">
        {{ one.environment }} : {{ explain(new CommandFailure(one.code, one.message)).text }} <code lang="en">{{ one.message }}</code>
      </li>
    </ul>
  </BaseBanner>
  <p v-if="found === undefined" role="status">{{ approvalText.reading }}</p>
  <BaseBanner v-else-if="found === null">
    <p>{{ approvalText.unread }}</p>
    <p><BaseButton @click="round += 1">{{ text.retry }}</BaseButton></p>
  </BaseBanner>
  <template v-else>
    <BaseBanner v-if="found.missing.length" severity="warning">
      <p><strong>{{ approvalText.missingTitle }}</strong> {{ approvalText.missing(found.missing.join(", ")) }}</p>
    </BaseBanner>
    <BaseBanner v-if="found.skipped.length" severity="warning">
      <p><strong>{{ approvalText.skippedTitle }}</strong></p>
      <ul>
        <li v-for="(one, at) in found.skipped" :key="at">
          {{ [one.project, one.workspace, one.environment].filter(Boolean).join(" · ") }} : {{ one.message }}
        </li>
      </ul>
    </BaseBanner>
    <BaseCard v-if="!found.items.length" as="div">
      <p><strong>{{ approvalText.none }}</strong></p>
      <p class="detail">{{ found.missing.length ? approvalText.noneAnswered : approvalText.noneDetail }}</p>
    </BaseCard>
    <BaseBanner v-if="found.items.some((i) => i.environment === 'local')" severity="warning">
      <p><strong>{{ approvalText.localTitle }}</strong> {{ approvalText.localDetail }}</p>
    </BaseBanner>
    <ApprovalCard
      v-for="item in found.items"
      :key="`${item.environment}/${item.project}/${item.command}/${item.fingerprint}`"
      :item="item"
      @approve="batch = [item]"
    />
  </template>
  <OperatorDialog
    v-if="batch"
    :title="approvalText.title(batch.length)"
    :lead="approvalText.lead"
    :label="approvalText.approve"
    :unlock="unlock"
    :help="approvalText.help(batch.length)"
    :action="approve"
    @close="close"
  >
    <ul class="gone">
      <li v-for="item in batch" :key="`${item.environment}/${item.project}/${item.command}/${item.fingerprint}`">
        <span class="mono">{{ item.command }}</span> · {{ approvalText.where(item.project, item.environment) }}
      </li>
    </ul>
  </OperatorDialog>
</template>
