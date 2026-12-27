<script setup lang="ts">
// The deploy key, the only thing of a deployment done by hand on GitHub.
import type { DataClient } from "../data/client";
import type { DeploymentStep } from "../data/types";
import { repositoryTopic } from "../documentation/topics";
import { deployText } from "../strings";
import GuidedPicture from "./GuidedPicture.vue";
import GuidedStep, { type GuidedState } from "./GuidedStep.vue";
import GuidedSteps, { type GuidedStepEntry } from "./GuidedSteps.vue";

defineProps<{
  client: DataClient;
  repository: string;
  environment: string;
  /** `null` once GitHub accepts it. */
  shown: NonNullable<DeploymentStep["key"]>;
  steps: GuidedStepEntry[];
  state: GuidedState;
  status: string;
}>();
const emit = defineEmits<{ quit: []; open: []; next: [] }>();
</script>

<template>
  <GuidedSteps v-slot="{ position }" :client="client" :topic="repositoryTopic.key" :name="deployText.guide" :subject="repository" :steps="steps" @quit="emit('quit')">
    <GuidedStep
      :title="deployText.keyTitle"
      :position="position"
      :say="deployText.keySay(environment)"
      :copies="[
        { label: deployText.keyName, value: shown.title },
        { label: deployText.keyValue, value: shown.public_key },
      ]"
      :todo="shown.old_fingerprint ? [deployText.keyDeleteOld(shown.old_fingerprint), ...deployText.keyTodo] : deployText.keyTodo"
      :action="deployText.keyAction"
      external
      :state="state"
      :status="status"
      @act="emit('open')"
      @next="emit('next')"
    >
      <template #picture>
        <GuidedPicture :address="`github.com/${repository}/settings/keys/new`" :caption="deployText.keyCaption">
          <div class="f">{{ shown.title }}</div>
          <div class="hot wide">ssh-ed25519 AAAA…</div>
          <div class="hot">✓ Allow write access</div>
          <div class="hot">Add key</div>
        </GuidedPicture>
      </template>
    </GuidedStep>
  </GuidedSteps>
</template>
