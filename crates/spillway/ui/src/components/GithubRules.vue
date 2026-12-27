<script setup lang="ts">
// The rulesets of the repository against what the project expects: how many in each state, then
// those to correct. Nothing here changes them.
import { computed, nextTick, ref, useTemplateRef } from "vue";

import type { DataClient } from "../data/client";
import type { Ruleset } from "../data/types";
import { shortTime } from "../format";
import type { RepositoryReading } from "../repository";
import { href } from "../route";
import { isCompared, needsFix, shownStates, worstFirst, type ShownState } from "../rulesets";
import { rulesetText as words } from "../strings";
import BaseButton from "./BaseButton.vue";
import BaseCard from "./BaseCard.vue";
import DeclareRules from "./DeclareRules.vue";
import RulesetDetail from "./RulesetDetail.vue";
import RulesetIcon from "./RulesetIcon.vue";
import RulesetRow from "./RulesetRow.vue";
import TechnicalDetail from "./TechnicalDetail.vue";

const props = defineProps<{ client: DataClient; repository: string; reader: RepositoryReading }>();

const { settings, failure, reading } = props.reader;
const offline = computed(() => failure.value !== null);
const rules = computed(() => worstFirst(settings.value?.rules ?? []));
const unknown = computed(() => {
  const read = settings.value;
  if (!read || isCompared(read)) return null;
  // A project that expects nothing misses nothing.
  if (read.definition === "invalid") return words.invalid;
  if (read.definition === "missing" || !read.declared) return null;
  return read.rulesets === "refused" ? words.refused : words.notInPlan;
});
const stateOf = (state: ShownState): ShownState => (offline.value ? "unread" : state);
const counts = computed(() =>
  shownStates
    .map((state) => ({ state, count: rules.value.filter((r) => stateOf(r.state) === state).length }))
    .filter((c) => c.count > 0),
);
const toFix = computed(() => rules.value.filter((r) => offline.value || needsFix(r)));
const others = computed(() => rules.value.filter((r) => !toFix.value.includes(r)));

const said = ref("");
async function check(): Promise<void> {
  if (reading.value) return;
  said.value = words.reading;
  await props.reader.refresh();
  const found = settings.value;
  if (offline.value || !found || !isCompared(found)) said.value = "";
  else {
    const count = found.rules.filter(needsFix).length;
    said.value = count ? words.toFix(count) : words.allGood;
  }
}

const section = useTemplateRef("section");
/**
 * The rule shown in full. It changes with each reading, and gets its number once it is imported;
 * the organisation may have one of the same name.
 */
const opened = ref<Pick<Ruleset, "name" | "id"> | null>(null);
const detailed = computed(() => {
  const same = rules.value.filter((r) => r.name === opened.value?.name);
  return same.find((r) => r.id === opened.value?.id) ?? same[0] ?? null;
});
const keyOf = (rule: Ruleset) => `${rule.name}/${rule.id}`;
async function close(): Promise<void> {
  const key = detailed.value && keyOf(detailed.value);
  opened.value = null;
  await nextTick();
  const rows = [...(section.value?.querySelectorAll<HTMLElement>("[data-rule]") ?? [])];
  const button = rows.find((row) => row.dataset.rule === key)?.querySelector("button");
  // Once corrected, it is among the others, that may be folded.
  const folded = button?.closest("details:not([open])")?.querySelector("summary");
  (folded ?? button ?? section.value?.querySelector("button"))?.focus();
}
</script>

<template>
  <section ref="section" aria-labelledby="project-rulesets">
    <div class="section-head">
      <h2 id="project-rulesets">{{ words.title }}</h2>
      <span v-if="settings" class="detail">{{ (offline ? words.lastRead : words.readAt)(shortTime(settings.observed_at)) }}</span>
      <BaseButton :name="words.checkName" :unavailable="reading" @click="check">{{ words.check }}</BaseButton>
    </div>
    <p role="status" class="detail">{{ said || (reading && !settings ? words.reading : "") }}</p>
    <p v-if="failure && !reading" class="reason">
      {{ failure.text }}
      <TechnicalDetail v-if="failure.detail" :words="failure.detail" />
      <a v-if="failure.code === 'github_not_linked'" class="inline" :href="href('link-github')">{{ words.link }}</a>
    </p>
    <template v-if="settings">
      <BaseCard v-if="unknown" as="p">{{ unknown }}</BaseCard>
      <BaseCard v-else-if="!settings.declared" as="div" class="undeclared">
        <div>
          <strong>{{ words.undeclared }}</strong>
          <p class="detail">{{ words.undeclaredDetail(rules.map((r) => r.name)) }}</p>
        </div>
        <DeclareRules :branch="settings.default_branch.actual" />
      </BaseCard>
      <BaseCard v-else as="div" class="rulesets">
        <p class="ruleset-counts">
          <span v-for="{ state, count } in counts" :key="state"><RulesetIcon :state="state" /> {{ words.count(count, state) }}</span>
        </p>
        <ul v-if="toFix.length" :aria-label="words.list">
          <RulesetRow v-for="rule in toFix" :key="keyOf(rule)" :data-rule="keyOf(rule)" :rule="rule" :offline="offline" @open="opened = rule" />
        </ul>
        <details v-if="others.length">
          <summary>{{ words.others(others.length, toFix.length === 0) }}</summary>
          <ul>
            <RulesetRow v-for="rule in others" :key="keyOf(rule)" :data-rule="keyOf(rule)" :rule="rule" :offline="offline" @open="opened = rule" />
          </ul>
        </details>
      </BaseCard>
    </template>
    <RulesetDetail v-if="detailed" :client="client" :repository="repository" :rule="detailed" :reader="reader" @close="close" />
  </section>
</template>
