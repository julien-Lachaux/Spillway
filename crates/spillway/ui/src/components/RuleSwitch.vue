<script setup lang="ts">
import { computed, ref, useId } from "vue";

import { usePerform } from "../actions";
import type { DataClient } from "../data/client";
import type { Rule, RulePlace } from "../data/types";
import ErrorHelp from "../documentation/ErrorHelp.vue";
import { rulesText, text } from "../strings";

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
const failure = ref<string | null>(null);

const note = computed(
  () => props.blocked ?? (props.place.reason && (rulesText.placeReason[props.place.reason] ?? props.place.reason)),
);
/** What is on can always be turned off: before the orchestrator starts again, for one. */
const reason = computed(() => (props.place.enabled ? null : note.value));

async function toggle(): Promise<void> {
  if (busy.value || reason.value) return;
  const { rule, place } = props;
  const enabled = !place.enabled;
  busy.value = true;
  failure.value = null;
  try {
    await perform(
      () => props.client.enableRule(props.orchestrator, rule.project, rule.name, place.name, enabled),
      (enabled ? rulesText.enabled : rulesText.disabled)(rule.title, place.name),
    );
  } catch (error) {
    failure.value = error instanceof Error ? error.message : String(error);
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
    <span v-if="failure" role="alert" class="reason">{{ text.actionFailed(failure) }} <ErrorHelp :error="failure" /></span>
  </div>
</template>
