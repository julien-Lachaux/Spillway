<script setup lang="ts">
// The one confirmation before a repository is trusted on an environment, or no longer is: what it
// changes there, in words, then the operator key where the environment has an operator account.
import { computed, ref } from "vue";

import { usePerform } from "../actions";
import { useSshAgent } from "../approvals";
import type { DataClient } from "../data/client";
import type { EnvironmentSnapshot, TrustedRepository } from "../data/types";
import { isShared } from "../model";
import { trustText as words } from "../strings";
import { isIsolated } from "../trust";
import BaseBanner from "./BaseBanner.vue";
import CheckBox from "./CheckBox.vue";
import OperatorDialog from "./OperatorDialog.vue";

const props = defineProps<{
  client: DataClient;
  environment: EnvironmentSnapshot & { name: string };
  repository: TrustedRepository;
  /** Its tasks at work there now. */
  running: number;
}>();
const emit = defineEmits<{ close: [] }>();

const perform = usePerform();
const sshAgent = useSshAgent();
const read = ref(false);

const name = computed(() => props.repository.repository);
const project = computed(() => props.repository.project ?? name.value);
const local = computed(() => props.environment.address === null);
const unlock = computed(() => (local.value ? "none" : sshAgent.value ? "agent" : "passphrase"));
const isolated = computed(() => isIsolated(props.repository.mode));
const others = computed(() =>
  (props.environment.repositories ?? []).map((r) => r.project).filter((p) => p !== props.repository.project),
);

const adds = !props.repository.trusted;
const removal = computed(() => {
  if (props.repository.project === null) return words.removeAbsent;
  if (isolated.value) return words.removeIsolated(project.value);
  return (props.repository.mode === "standard" ? words.removeStandard : words.removeUnknown)(project.value, props.environment.name);
});
const change = (passphrase: string | undefined) =>
  perform(
    () => props.client.changeTrust(props.environment.name, name.value, adds, passphrase),
    (adds ? words.added : words.removed)(name.value, props.environment.name),
  );
</script>

<template>
  <OperatorDialog
    :title="(adds ? words.addTitle : words.removeTitle)(name, environment.name)"
    :lead="adds ? words.addLead : removal"
    :label="adds ? words.add : words.remove"
    :unlock="unlock"
    :help="words.help(environment.name)"
    :held="adds && !read ? words.notRead : null"
    :danger="!adds"
    :action="change"
    @close="emit('close')"
  >
    <template v-if="adds">
      <p><strong>{{ words.changes }}</strong></p>
      <ul>
        <li>{{ words.standard(project, environment.name, isolated) }}</li>
        <li>{{ words.reach(others) }}</li>
        <li>{{ words.notTheFolder }}</li>
        <li v-if="isShared(environment)">{{ words.topLevel }}</li>
      </ul>
      <p class="detail">{{ words.otherWay }}</p>
    </template>
    <p v-else-if="running && !isolated">{{ words.running(running) }}</p>
    <BaseBanner v-if="local" severity="warning">
      <p><strong>{{ words.localTitle }}</strong> {{ words.localDetail }}</p>
    </BaseBanner>
    <template v-if="adds" #form>
      <CheckBox v-model="read">{{ words.read }}</CheckBox>
    </template>
  </OperatorDialog>
</template>
