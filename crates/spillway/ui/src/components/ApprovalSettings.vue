<script setup lang="ts">
import { ref, useId } from "vue";

import type { Settings } from "../data/types";
import { approvalText, text } from "../strings";
import OperatorDialog from "./OperatorDialog.vue";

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
  <div class="card">
    <p class="detail">{{ approvalText.settingsAbout }}</p>
    <p class="setting">
      <span>
        {{ approvalText.agent }}
        <span :id="id" class="detail">{{ sshAgent ? approvalText.agentOn : approvalText.agentOff }}</span>
      </span>
      <button
        type="button"
        role="switch"
        class="switch"
        :aria-checked="sshAgent"
        :aria-label="approvalText.agentSwitch"
        :aria-describedby="id"
        @click="toggle"
      ></button>
    </p>
  </div>
  <p v-if="failed" role="alert">{{ text.saveFailed }}</p>
  <div v-if="sshAgent" class="banner" data-severity="warning">
    <p><strong>{{ approvalText.agentWarningTitle }}</strong> {{ approvalText.agentWarning }}</p>
  </div>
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
