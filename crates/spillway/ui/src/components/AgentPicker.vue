<script setup lang="ts">
// Which agents the project has, all at once: one pull request writes only what differs from what
// Spillway deduces. What turning an agent off changes is said under it, before anything is sent.
import { DialogClose, DialogContent, DialogDescription, DialogOverlay, DialogPortal, DialogRoot, DialogTitle } from "reka-ui";
import { computed, nextTick, reactive, ref, useId, watch } from "vue";

import { usePerform } from "../actions";
import type { DataClient } from "../data/client";
import type { AgentSettings, PullRequest, Rule } from "../data/types";
import { explain, type Explained } from "../failure";
import { isEnabled } from "../model";
import { agentGroups, agentName, agentPickerText as words, agentReason, agentText, text } from "../strings";
import BaseBanner from "./BaseBanner.vue";
import BaseButton from "./BaseButton.vue";
import ChoiceCard from "./ChoiceCard.vue";
import FailureNote from "./FailureNote.vue";
import LockedKey from "./LockedKey.vue";

const given = defineProps<{ client: DataClient; project: string; repository: string; settings: AgentSettings; rules: Rule[] }>();
// As it opened: what is read again meanwhile must not pass for a choice of the operator.
const props = { ...given };
const emit = defineEmits<{ opened: [request: PullRequest]; close: []; left: [] }>();

const id = useId();
const perform = usePerform();
const open = ref(true);
const busy = ref(false);
const failure = ref<Explained | null>(null);
const byKey = computed(() => new Map(props.settings.agents.map((agent) => [agent.key, agent])));
const chosen = reactive<Record<string, boolean>>(Object.fromEntries(props.settings.agents.map((a) => [a.key, a.active])));

const turned = (active: boolean) => props.settings.agents.filter((a) => chosen[a.key] === active && a.active !== active).map((a) => a.key);
const off = computed(() => turned(false));
const on = computed(() => turned(true));
const automatic = computed(() => props.settings.agents.every((a) => chosen[a.key] === a.automatic));
const unreviewed = computed(() => !chosen["review-code"] && !chosen["review-security"]);

/** What turning it off changes. */
function lost(key: string): string[] {
  if (!off.value.includes(key)) return [];
  const rules = props.rules.filter((r) => r.action.kind === "agent" && r.action.agent === key && isEnabled(r));
  return [...(words.lost[key] ? [words.lost[key]] : []), ...(rules.length ? [words.rules(rules.map((r) => r.title))] : [])];
}
// What it changes appears under the choice, which may be at the bottom of what is in sight.
watch(off, async (now, before) => {
  const added = now.find((key) => !before.includes(key));
  if (!added) return;
  await nextTick();
  document.getElementById(`${id}-${added}-lost`)?.scrollIntoView?.({ block: "nearest" });
});
function reset(): void {
  for (const agent of props.settings.agents) chosen[agent.key] = agent.automatic;
}
function toggle(wanted: boolean): void {
  if (busy.value) return;
  open.value = wanted;
  if (!wanted) emit("close");
}

const held = computed(() => off.value.length + on.value.length === 0);
async function send(): Promise<void> {
  if (busy.value || held.value) return;
  busy.value = true;
  failure.value = null;
  let number: number | null = null;
  try {
    await perform(async () => {
      // Only these: another change may have been merged since this was read.
      const changed = Object.fromEntries([...off.value, ...on.value].map((key) => [key, chosen[key]!]));
      const request = await props.client.changeAgents(props.repository, changed);
      number = request?.number ?? null;
      if (request) emit("opened", request);
    }, () => (number === null ? words.unchanged : words.done(number)));
    busy.value = false;
    toggle(false);
  } catch (error) {
    failure.value = explain(error);
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <DialogRoot :open="open" @update:open="toggle">
    <DialogPortal>
      <DialogOverlay class="overlay" />
      <DialogContent class="dialog form-dialog agent-dialog" @close-auto-focus.prevent="emit('left')">
        <DialogTitle>{{ words.title(project) }}</DialogTitle>
        <DialogDescription>{{ words.lead }}</DialogDescription>
        <form class="form" novalidate @submit.prevent="send">
          <fieldset v-for="group in agentGroups" :key="group.name" class="choices agent-choices">
            <legend>{{ group.name }}</legend>
            <div v-for="key in group.agents" :key="key" class="field">
              <ChoiceCard v-model="chosen[key]" type="checkbox" :aria-labelledby="`${id}-${key}`" :aria-describedby="`${id}-${key}-what ${id}-${key}-lost`">
                <strong :id="`${id}-${key}`">{{ agentName(key) }}</strong>
                <span :id="`${id}-${key}-what`" class="detail">
                  {{ agentText[key]?.mission }}
                  <span v-if="chosen[key] === byKey.get(key)?.automatic" class="origin">{{ words.automatic(agentReason[byKey.get(key)!.why] ?? "") }}</span>
                  <span v-else class="origin">{{ words.own(byKey.get(key)!.automatic) }}</span>
                </span>
              </ChoiceCard>
              <div :id="`${id}-${key}-lost`" role="status">
                <p v-for="one in lost(key)" :key="one" class="reason">{{ one }}</p>
              </div>
            </div>
          </fieldset>
          <div role="status">
            <BaseBanner v-if="unreviewed" severity="danger">
              <p><strong>{{ words.unreviewedTitle }}</strong> {{ words.unreviewed }}</p>
            </BaseBanner>
            <p v-if="off.length" class="summary-line"><strong>{{ words.off }}</strong> {{ off.map(agentName).join(", ") }}. {{ words.offDetail }}</p>
            <p v-if="on.length" class="summary-line"><strong>{{ words.on }}</strong> {{ on.map(agentName).join(", ") }}.</p>
            <p v-if="held" :id="`${id}-held`" class="detail">{{ words.same }}</p>
          </div>
          <p v-if="failure"><FailureNote :failure="failure" /></p>
          <LockedKey :client="client" :failure="failure" @opened="send" />
          <p class="dialog-actions">
            <span class="back"><BaseButton look="ghost" :unavailable="automatic" @click="reset">{{ words.reset }}</BaseButton></span>
            <DialogClose as-child><BaseButton :unavailable="busy">{{ text.cancel }}</BaseButton></DialogClose>
            <BaseButton type="submit" look="primary" :unavailable="held || busy" :aria-describedby="held ? `${id}-held` : undefined">{{ words.submit }}</BaseButton>
          </p>
        </form>
      </DialogContent>
    </DialogPortal>
  </DialogRoot>
</template>
