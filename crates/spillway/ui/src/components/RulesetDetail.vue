<script setup lang="ts">
// A ruleset, point by point: what the project expects and what GitHub has.
import { DialogContent, DialogDescription, DialogOverlay, DialogPortal, DialogRoot, DialogTitle } from "reka-ui";
import { computed, ref } from "vue";

import type { DataClient } from "../data/client";
import type { Ruleset } from "../data/types";
import { explain, type Explained } from "../failure";
import { shortTime } from "../format";
import type { RepositoryReading } from "../repository";
import { difference, needsFix, severityOf, shownPoints, summary, type ShownState } from "../rulesets";
import { rulesetState, rulesetText as words } from "../strings";
import BaseButton from "./BaseButton.vue";
import FailureNote from "./FailureNote.vue";
import RulesetIcon from "./RulesetIcon.vue";
import StatePill from "./StatePill.vue";
import StateSign from "./StateSign.vue";

const props = defineProps<{ client: DataClient; repository: string; rule: Ruleset; reader: RepositoryReading }>();
const emit = defineEmits<{ close: [] }>();

const { settings, failure, reading } = props.reader;
const offline = computed(() => failure.value !== null);
const state = computed<ShownState>(() => (offline.value ? "unread" : props.rule.state));
const points = computed(() => shownPoints(props.rule));
const toFix = computed(() => !offline.value && needsFix(props.rule));
const how = computed(() => {
  const found = props.rule.state;
  return toFix.value && found !== "ok" && found !== "extra" ? words.how[found] : null;
});
const states = computed(() => ({
  expected: props.rule.state === "extra" ? words.noRule : words.active,
  actual: { off: words.inactive, missing: words.absent, gap: words.active, ok: words.active, extra: words.active }[props.rule.state],
}));

const said = ref("");
const failed = ref<Explained | null>(null);
const opening = ref(false);

async function again(): Promise<void> {
  if (reading.value) return;
  said.value = words.reading;
  failed.value = null;
  const before = JSON.stringify(props.rule);
  await props.reader.refresh();
  // The failure is said by the text of the dialog.
  if (offline.value) said.value = "";
  else said.value = props.rule.state === "ok" ? words.nowGood : JSON.stringify(props.rule) === before ? words.unchanged : "";
}

async function open(): Promise<void> {
  if (opening.value) return;
  opening.value = true;
  failed.value = null;
  try {
    if (props.rule.id === null) {
      said.value = words.saved(await props.client.writeRuleFiles(props.repository, [props.rule.name]));
      await props.client.openRepositoryPage(props.repository, "rules");
    } else await props.client.openRepositoryPage(props.repository, { rule: props.rule.id });
  } catch (error) {
    failed.value = explain(error);
  } finally {
    opening.value = false;
  }
}
</script>

<template>
  <DialogRoot :open="true" @update:open="(value) => value || emit('close')">
    <DialogPortal>
      <DialogOverlay class="overlay" />
      <!-- The list gives the focus back: a corrected rule may have moved in it. -->
      <DialogContent class="dialog ruleset-detail" @close-auto-focus.prevent>
        <DialogTitle class="ruleset-title"><RulesetIcon :state="state" /> {{ rule.name }}</DialogTitle>
        <DialogDescription class="detail"><span class="mono">{{ repository }}</span> · {{ rule.covers.join(", ") }}</DialogDescription>
        <p>{{ summary(rule, offline)[0] }}<template v-if="offline"> {{ summary(rule, offline)[1] }}</template><template v-else-if="rule.inherited"> {{ words.inherited }}</template></p>
        <div v-if="!offline" class="scroll" role="region" tabindex="0" :aria-label="words.caption">
          <table>
            <caption class="visually-hidden">{{ words.caption }}</caption>
            <thead>
              <tr><th v-for="column in words.columns" :key="column" scope="col">{{ column }}</th></tr>
            </thead>
            <tbody>
              <tr>
                <th scope="row">{{ words.state }}</th>
                <td>{{ states.expected }}</td>
                <td>{{ states.actual }}</td>
                <td>
                  <StatePill v-if="states.expected === states.actual" severity="ok">{{ words.same }}</StatePill>
                  <span v-else class="ruleset-state" :data-severity="severityOf[rule.state]">{{ rule.state === "extra" ? words.unexpected : rulesetState[rule.state] }}</span>
                </td>
              </tr>
              <tr v-for="point in points" :key="point.field">
                <th scope="row">{{ words.point(point.field, rule.target) }}</th>
                <td>{{ point.field === "checks" ? words.ownChecks : words.value(point.field, point.expected) }}</td>
                <td>{{ words.value(point.field, point.actual) }}</td>
                <td>
                  <span v-if="point.field === 'checks'" class="detail">{{ words.notCompared }}</span>
                  <StatePill v-else-if="point.same" severity="ok">{{ words.same }}</StatePill>
                  <span v-else-if="rule.state === 'extra'" class="detail">{{ words.unexpected }}</span>
                  <span v-else class="ruleset-state" :data-severity="severityOf[rule.state]">
                    <StateSign :level="rule.state === 'gap' ? 'warning' : 'danger'" />{{ " " }}<span class="sentence">{{ Array.isArray(point.expected) && Array.isArray(point.actual) ? difference(point) : words.different }}</span>
                  </span>
                </td>
              </tr>
              <tr v-if="rule.state !== 'missing'">
                <th scope="row">{{ words.bypass }}</th>
                <td>—</td>
                <td class="detail">{{ words.bypassUnknown }}</td>
                <td class="detail">{{ words.bypassResult }}</td>
              </tr>
            </tbody>
          </table>
        </div>
        <template v-if="how">
          <h3>{{ words.fix }}</h3>
          <p>{{ how }} {{ words.neverChanges }}</p>
        </template>
        <p v-if="failed"><FailureNote :failure="failed" /></p>
        <p role="status" class="detail">{{ said }}</p>
        <p class="dialog-actions">
          <span v-if="settings && !offline" class="detail">{{ words.readAt(shortTime(settings.observed_at)) }}</span>
          <BaseButton @click="emit('close')">{{ words.close }}</BaseButton>
          <BaseButton v-if="toFix || offline" :unavailable="reading" @click="again">{{ words.again }}</BaseButton>
          <BaseButton v-if="!offline" :look="toFix ? 'primary' : undefined" :unavailable="opening" @click="open">
            {{ rule.id === null ? words.save : words.open }}<span aria-hidden="true"> ↗</span>
          </BaseButton>
        </p>
      </DialogContent>
    </DialogPortal>
  </DialogRoot>
</template>
