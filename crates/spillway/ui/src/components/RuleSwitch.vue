<script setup lang="ts">
import { computed, ref, useId } from "vue";

import { usePerform } from "../actions";
import type { DataClient } from "../data/client";
import type { Rule, RulePlace } from "../data/types";
import { rulesText, text } from "../strings";

const props = defineProps<{
  client: DataClient;
  orchestrator: string;
  rule: Rule;
  place: RulePlace;
  /** Why nothing can be changed now, for the whole project. */
  blocked: string | null;
}>();

const id = useId();
const perform = usePerform();
const busy = ref(false);
const failure = ref<string | null>(null);

/** An environment that cannot take the rule any more can still be turned off. */
const reason = computed(() => {
  if (props.blocked) return props.blocked;
  if (props.place.enabled || props.place.reason === null) return null;
  return rulesText.placeReason[props.place.reason] ?? props.place.reason;
});
const note = computed(
  () => reason.value ?? (props.place.reason && (rulesText.placeReason[props.place.reason] ?? props.place.reason)),
);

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
    <span v-if="failure" role="alert" class="reason">{{ text.actionFailed(failure) }}</span>
  </div>
</template>
