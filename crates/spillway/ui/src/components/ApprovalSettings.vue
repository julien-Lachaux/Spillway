<script setup lang="ts">
import { ref, useId } from "vue";

import type { Settings } from "../data/types";
import { approvalText, text } from "../strings";
import BaseBanner from "./BaseBanner.vue";
import BaseCard from "./BaseCard.vue";
import OperatorDialog from "./OperatorDialog.vue";
import ToggleSwitch from "./ToggleSwitch.vue";

const props = defineProps<{ sshAgent: boolean; save: (change: Partial<Settings>) => Promise<void> }>();

const id = useId();
const asking = ref(false);
const failed = ref(false);

/** Off is applied at once: only what weakens the key is confirmed. */
async function toggle(): Promise<void> {
  failed.value = false;
  if (!props.sshAgent) {
    asking.value = true;
    return;
  }
  try {
    await props.save({ ssh_agent: false });
  } catch {
    failed.value = true;
  }
}
</script>

<template>
  <BaseCard as="div">
    <p class="detail">{{ approvalText.settingsAbout }}</p>
    <p class="setting">
      <span>
        {{ approvalText.agent }}
        <span :id="id" class="detail">{{ sshAgent ? approvalText.agentOn : approvalText.agentOff }}</span>
      </span>
      <ToggleSwitch :on="sshAgent" :name="approvalText.agentSwitch" :aria-describedby="id" @click="toggle" />
    </p>
  </BaseCard>
  <p v-if="failed" role="alert">{{ text.saveFailed }}</p>
  <BaseBanner v-if="sshAgent" severity="warning">
    <p><strong>{{ approvalText.agentWarningTitle }}</strong> {{ approvalText.agentWarning }}</p>
  </BaseBanner>
  <OperatorDialog
    v-if="asking"
    :title="approvalText.agentAsk"
    :lead="`${approvalText.agentWarningTitle}. ${approvalText.agentWarning}`"
    :label="approvalText.agentEnable"
    unlock="none"
    help=""
    :action="() => save({ ssh_agent: true })"
    @close="asking = false"
  />
</template>

<style scoped>
.setting {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 1rem;
  margin-bottom: 0;
}

.setting .detail {
  display: block;
}
</style>
