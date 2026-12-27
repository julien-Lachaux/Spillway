<script setup lang="ts">
// A ruleset in the list. Its summary shows under the pointer or the focus, over what follows.
import { computed, onUnmounted, ref, useId, watch } from "vue";

import type { Ruleset } from "../data/types";
import { severityOf, summary, type ShownState } from "../rulesets";
import { rulesetState, rulesetText } from "../strings";
import BaseButton from "./BaseButton.vue";
import RulesetIcon from "./RulesetIcon.vue";

const props = defineProps<{ rule: Ruleset; offline: boolean }>();
const emit = defineEmits<{ open: [] }>();

const id = useId();
const state = computed<ShownState>(() => (props.offline ? "unread" : props.rule.state));
const said = computed(() => summary(props.rule, props.offline));
const gaps = computed(() => (state.value === "gap" ? props.rule.points.filter((p) => !p.same).length : 0));

const shown = ref(false);
/** Escape closes it, where the pointer and the focus are left alone (WCAG 1.4.13). */
function escape(event: KeyboardEvent): void {
  if (event.key === "Escape") shown.value = false;
}
watch(shown, (on) => document[on ? "addEventListener" : "removeEventListener"]("keydown", escape as EventListener));
onUnmounted(() => document.removeEventListener("keydown", escape));

/** The focus of a click is no question about the rule. */
function focused(event: FocusEvent): void {
  if ((event.target as HTMLElement).matches(":focus-visible")) shown.value = true;
}
</script>

<template>
  <li class="ruleset" @mouseenter="shown = true" @mouseleave="shown = false" @focusin="focused" @focusout="shown = false">
    <RulesetIcon :state="state" />
    <strong>{{ rule.name }}</strong>
    <span class="mono detail">{{ rule.covers.join(", ") }}</span>
    <span class="ruleset-state" :data-severity="severityOf[state]">{{ rulesetState[state] }}<template v-if="gaps"> ({{ gaps }})</template></span>
    <BaseButton :name="rulesetText.detailName(rule.name)" :aria-describedby="id" @click="emit('open')">{{ rulesetText.detail }}</BaseButton>
    <span :id="id" class="visually-hidden">{{ rulesetState[state] }}. {{ said.join(" ") }}</span>
    <!-- The button's description says the same. -->
    <div v-if="shown" class="ruleset-tip" aria-hidden="true">
      <strong :data-severity="severityOf[state]" class="ruleset-state">{{ rulesetState[state] }}</strong>
      <ul>
        <li v-for="line in said" :key="line">{{ line }}</li>
      </ul>
    </div>
  </li>
</template>
