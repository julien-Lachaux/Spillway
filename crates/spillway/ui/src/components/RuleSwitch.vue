<script setup lang="ts">
import { computed, ref, useId } from "vue";

import { usePerform } from "../actions";
import { useSshAgent } from "../approvals";
import type { DataClient } from "../data/client";
import type { Rule, RulePlace } from "../data/types";
import { explain, type Explained } from "../failure";
import { approvalText, rulesText } from "../strings";
import FailureNote from "./FailureNote.vue";
import OperatorDialog from "./OperatorDialog.vue";

const props = defineProps<{
  client: DataClient;
  orchestrator: string;
  rule: Rule;
  place: RulePlace;
  /** Why no rule of the project can be turned on now. */
  blocked: string | null;
}>();

const id = useId();
const perform = usePerform();
const busy = ref(false);
const failure = ref<Explained | null>(null);
const sshAgent = useSshAgent();
const asking = ref(false);

const note = computed(
  () => props.blocked ?? (props.place.reason && (rulesText.placeReason[props.place.reason] ?? props.place.reason)),
);
/** What is on can always be turned off: before the orchestrator starts again, for one. */
const reason = computed(() => (props.place.enabled ? null : note.value));

async function change(enabled: boolean, passphrase?: string): Promise<void> {
  const { rule, place } = props;
  await perform(
    () => props.client.enableRule(props.orchestrator, rule.project, rule.name, place.name, enabled, passphrase),
    (enabled ? rulesText.enabled : rulesText.disabled)(rule.title, place.name),
  );
}

async function toggle(): Promise<void> {
  if (busy.value || reason.value) return;
  const enabled = !props.place.enabled;
  failure.value = null;
  // On a remote orchestrator, only the operator account turns a rule on. Off needs no key.
  if (enabled && props.orchestrator !== "local" && !sshAgent.value) {
    asking.value = true;
    return;
  }
  busy.value = true;
  try {
    await change(enabled);
  } catch (error) {
    failure.value = explain(error);
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <div class="rule-place">
    <span class="mono" aria-hidden="true">{{ place.name }}</span>
    <button
      type="button"
      role="switch"
      class="switch"
      :aria-checked="place.enabled"
      :aria-label="rulesText.switchName(rule.title, place.name)"
      :aria-disabled="busy || reason !== null"
      :aria-describedby="note ? id : undefined"
      @click="toggle"
    ></button>
    <!-- The switch says its state by itself. -->
    <span v-if="!busy" class="detail" aria-hidden="true">{{ place.enabled ? rulesText.on : rulesText.off }}</span>
    <span role="status" class="detail">{{ busy ? rulesText.applying : "" }}</span>
    <span v-if="note" :id="id" class="detail">{{ note }}</span>
    <FailureNote v-if="failure" :failure="failure" />
    <OperatorDialog
      v-if="asking"
      :title="approvalText.ruleTitle(rule.title, place.name)"
      :lead="approvalText.ruleLead"
      :label="approvalText.ruleEnable"
      unlock="passphrase"
      :help="approvalText.helpRule"
      :action="(passphrase) => change(true, passphrase)"
      @close="asking = false"
    />
  </div>
</template>
