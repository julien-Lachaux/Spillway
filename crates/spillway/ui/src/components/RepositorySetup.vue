<script setup lang="ts">
// What the repository still lacks on GitHub, and the guide that finishes it one step at a time.
import { computed, nextTick, onUnmounted, ref, useTemplateRef, watch } from "vue";

import { usePerform } from "../actions";
import type { DataClient } from "../data/client";
import type { RepositoryPage } from "../data/types";
import { repositoryTopic } from "../documentation/topics";
import { explain, type Explained } from "../failure";
import type { RepositoryReading, RepositoryStep, StepState } from "../repository";
import { needsFix, severityOf, summary, worstFirst } from "../rulesets";
import { deployText, repositoryText as words, rulesetState, rulesetText } from "../strings";
import BaseButton from "./BaseButton.vue";
import BaseCard from "./BaseCard.vue";
import GuidedEnd from "./GuidedEnd.vue";
import GuidedPicture from "./GuidedPicture.vue";
import GuidedStep, { type GuidedCopy, type GuidedState } from "./GuidedStep.vue";
import GuidedSteps from "./GuidedSteps.vue";
import RulesetIcon from "./RulesetIcon.vue";
import StatePill from "./StatePill.vue";

const props = defineProps<{ client: DataClient; repository: string; reader: RepositoryReading }>();

/** GitHub is asked again soon, then less and less often, up to this many seconds. */
const LONGEST_WAIT = 15;

const { settings, keys, steps, failure } = props.reader;
const perform = usePerform();
const done = computed(() => steps.value.filter((s) => s.state === "done").length);
/** What could not be verified is no reason to keep asking. */
const lacking = computed(() => steps.value.some((s) => s.state === "todo"));

/** The steps of the guide: one that is settled stays in the list. */
const guide = ref<RepositoryStep[] | null>(null);
const at = ref(0);
const step = computed(() => guide.value?.[at.value]);
const stateOf = (id: RepositoryStep): StepState | undefined => steps.value.find((s) => s.id === id)?.state;

const state = ref<GuidedState>("idle");
const status = ref("");
/** The words of the core about a failure. */
const detail = ref<string | null>(null);
/** The clone whose key is to be added, and that key. */
const clone = ref<string | null>(null);
const shown = ref<{ title: string; public_key: string } | null>(null);

const toFix = computed(() => worstFirst(settings.value?.rules ?? []).filter(needsFix));
const missing = computed(() => toFix.value.filter((r) => r.state === "missing").map((r) => r.name));
const branch = computed(() => settings.value?.default_branch);

/** Changes with the step: an answer that comes after it is dropped. */
let turn = 0;
let timer: ReturnType<typeof setTimeout> | undefined;

function show(next: GuidedState, said = ""): void {
  state.value = next;
  status.value = said;
  detail.value = null;
}

const okText = (id: RepositoryStep): string =>
  id === "access" ? words.steps.access.ok(props.repository) : words.steps[id].ok;

/** Why a step is neither done nor something to do. */
const unknownText = (id: RepositoryStep): string => {
  if (id === "key") return words.steps.key.unknown;
  if (id !== "rules") return words.unverified;
  if (settings.value?.definition === "invalid") return rulesetText.invalid;
  return settings.value?.rulesets === "refused" ? rulesetText.refused : rulesetText.notInPlan;
};

/** Where the step stands now, as last read. `true` once there is nothing left to wait for. */
function settle(id: RepositoryStep): boolean {
  const now = stateOf(id);
  if (now === "done") show("checked", okText(id));
  // Another plan, a definition to correct: the operator goes on without it.
  else if (now === "unknown" && id === "rules") show("opened", unknownText(id));
  else return false;
  return true;
}

async function enter(): Promise<void> {
  turn++;
  clearTimeout(timer);
  const now = step.value;
  if (!now || settle(now)) return;
  show("idle");
  if (now === "key") await showKey();
}
watch(at, enter);
onUnmounted(leave);
function leave(): void {
  turn++;
  clearTimeout(timer);
}

function failed(why: Explained): void {
  show("failed", why.text);
  detail.value = why.detail;
}

/** The key to add: of a clone GitHub refuses, else of one that could not be tested. */
async function showKey(): Promise<void> {
  const mine = turn;
  const found =
    keys.value.find((k) => k.state === "revoked") ?? keys.value.find((k) => k.state === "unknown") ?? keys.value[0];
  if (!found) return;
  clone.value = found.environment;
  shown.value = null;
  try {
    const key = await props.client.showKey(found.environment, found.project);
    if (mine === turn) shown.value = key;
  } catch (error) {
    if (mine === turn) failed(explain(error));
  }
}

/** A key that no environment can test would stop the guide for nothing. */
const guided = (): RepositoryStep[] => steps.value.filter((s) => s.state !== "unknown" || s.id === "rules").map((s) => s.id);

async function start(): Promise<void> {
  guide.value = guided();
  at.value = Math.max(0, guide.value.findIndex((id) => stateOf(id) === "todo"));
  await enter();
}

function next(): void {
  const known = guide.value ?? [];
  // Nothing was known of the repository before the app had access to it.
  guide.value = [...known, ...guided().filter((id) => !known.includes(id))];
  at.value++;
}

const seconds = (nth: number) => Math.min(2 * nth, LONGEST_WAIT);
const waitingText = (id: RepositoryStep): string =>
  id === "key" ? words.steps.key.waiting(clone.value ?? "") : words.steps[id].waiting;

/** Asks again until the step is settled; the first refusal of GitHub to answer stops it. */
function wait(id: RepositoryStep, nth = 1): void {
  const mine = turn;
  clearTimeout(timer);
  timer = setTimeout(async () => {
    if (id === "key") await props.reader.checkKey(clone.value!);
    else await props.reader.read();
    if (mine !== turn || settle(id)) return;
    if (id !== "key" && failure.value && failure.value.code !== "no_access") return failed(failure.value);
    if (id === "key" && keys.value.find((k) => k.environment === clone.value)?.state === "unknown") {
      return show("failed", unknownText(id));
    }
    // This key is accepted, and another environment still has one to add.
    if (id === "key" && keys.value.find((k) => k.environment === clone.value)?.state === "active") {
      show("idle");
      return void showKey();
    }
    wait(id, nth + 1);
  }, seconds(nth) * 1000);
}

async function act(): Promise<void> {
  const id = step.value;
  if (!id) return;
  const mine = turn;
  const again = state.value === "waiting";
  let said = waitingText(id);
  try {
    if (id === "key") {
      if (!shown.value) return void (await showKey());
      // The key stays on the screen when it cannot be copied.
      await navigator.clipboard?.writeText(shown.value.public_key).catch(() => (said = deployText.keyNotCopied));
      await props.client.openGithubPage("deploy-key", props.repository);
    } else {
      if (id === "rules" && missing.value.length && !again) {
        said = `${rulesetText.saved(await props.client.writeRuleFiles(props.repository, missing.value))}. ${said}`;
      }
      const page: RepositoryPage = id === "access" ? "access" : id === "rules" ? "rules" : "settings";
      await props.client.openRepositoryPage(props.repository, page);
    }
  } catch (error) {
    if (mine === turn) failed(explain(error));
    return;
  }
  if (mine !== turn || again) return;
  if (state.value === "opened") return;
  show("waiting", said);
  wait(id);
}

/** What the operator went on without, at the end. */
const skipped = computed(() => (guide.value ?? []).some((id) => stateOf(id) !== "done"));
const card = useTemplateRef("card");
async function close(finished: boolean): Promise<void> {
  leave();
  const all = finished && !skipped.value;
  guide.value = null;
  if (all) await perform(() => Promise.resolve(), words.finished);
  await nextTick();
  // Once everything is done the card is gone: the rules come next on the page.
  const next = (card.value?.$el as HTMLElement | undefined)?.querySelector("button") ?? document.querySelector<HTMLElement>("[aria-labelledby=project-rulesets] button");
  next?.focus();
}

const copies = computed<GuidedCopy[]>(() =>
  step.value === "key" && shown.value
    ? [
        { label: deployText.keyName, value: shown.value.title },
        { label: deployText.keyValue, value: shown.value.public_key },
      ]
    : [],
);
const title = computed(() => (step.value === "key" ? deployText.keyTitle : words.steps[step.value ?? "access"].title));
const say = computed(() => {
  if (step.value === "access") return words.steps.access.say(props.repository);
  if (step.value === "key") return deployText.keySay(clone.value ?? "");
  if (step.value === "rules") return words.steps.rules.say;
  return words.steps.branch.say(branch.value?.expected ?? "", branch.value?.actual ?? "");
});
const todo = computed<string[]>(() => {
  if (step.value === "key") return deployText.keyTodo;
  if (step.value === "branch") return words.steps.branch.todo(branch.value?.expected ?? "");
  if (step.value !== "rules") return [];
  const has = (wanted: string) => toFix.value.some((r) => r.state === wanted);
  return [
    ...(has("missing") ? [words.steps.rules.importTodo] : []),
    ...(has("off") ? [words.steps.rules.offTodo] : []),
    ...(has("gap") ? [words.steps.rules.gapTodo] : []),
  ];
});
const action = computed(() => {
  if (step.value === "key") return deployText.keyAction;
  if (step.value === "rules") return words.steps.rules.action(missing.value.length);
  return words.steps[step.value ?? "access"].action;
});
</script>

<template>
  <BaseCard v-if="lacking" ref="card" class="repository-card" aria-labelledby="project-repository">
    <div>
      <h2 id="project-repository">{{ words.card }}</h2>
      <p class="detail">{{ words.progress(done, steps.length) }}</p>
    </div>
    <ul>
      <li v-for="one in steps" :key="one.id">
        <StatePill :severity="one.state === 'done' ? 'ok' : one.state === 'todo' ? 'warning' : undefined">{{ words.steps[one.id].short }}</StatePill>
        <span class="visually-hidden"> : {{ words.stateOf[one.state] }}</span>
      </li>
    </ul>
    <BaseButton look="primary" @click="start">{{ words.finish }}</BaseButton>
  </BaseCard>
  <GuidedSteps
    v-if="guide"
    :client="client"
    :name="words.name"
    :topic="step && repositoryTopic[step]"
    :subject="repository"
    :steps="guide.map((id, index) => ({ id, label: words.steps[id].short, state: index === at ? 'current' : stateOf(id) === 'done' ? 'checked' : 'todo' }))"
    @quit="close(!step)"
  >
    <template #default="{ position }">
      <GuidedStep
        v-if="step"
        :key="`${step}/${clone}`"
        :title="title"
        :position="position"
        :say="say"
        :copies="copies"
        :todo="todo"
        :action="action"
        external
        :manual="words.steps.rules.without"
        :state="state"
        :status="status"
        :detail="detail"
        :previous="at > 0"
        @act="act"
        @next="next"
        @previous="at--"
      >
        <ul v-if="step === 'rules' && toFix.length" class="ruleset-todo">
          <li v-for="rule in toFix" :key="`${rule.name}/${rule.id}`">
            <RulesetIcon :state="rule.state" />
            <div>
              <strong>{{ rule.name }}</strong> <span class="mono detail">{{ rule.covers.join(", ") }}</span>
              <div class="ruleset-state" :data-severity="severityOf[rule.state]">{{ rulesetState[rule.state] }}</div>
              <div v-if="rule.state === 'gap'" class="detail">{{ summary(rule).slice(1).join(" ") }}</div>
            </div>
          </li>
        </ul>
        <template #picture>
          <GuidedPicture v-if="step === 'access'" address="github.com/settings/installations/…" :caption="words.steps.access.picture">
            <div class="f">◉ Only select repositories</div>
            <div class="hot">＋ {{ repository.split("/")[1] }}</div>
            <i style="width: 60%"></i>
            <div class="hot">Save</div>
          </GuidedPicture>
          <GuidedPicture v-else-if="step === 'key'" :address="`github.com/${repository}/settings/keys/new`" :caption="deployText.keyCaption">
            <div class="f">{{ shown?.title }}</div>
            <div class="hot wide">ssh-ed25519 AAAA…</div>
            <div class="hot">✓ Allow write access</div>
            <div class="hot">Add key</div>
          </GuidedPicture>
          <GuidedPicture v-else-if="step === 'rules'" :address="`github.com/${repository}/settings/rules`" :caption="words.steps.rules.picture">
            <div class="hot">New ruleset ▾</div>
            <div class="f">New branch ruleset</div>
            <div class="hot">Import a ruleset</div>
            <i style="width: 70%"></i><i style="width: 50%"></i>
          </GuidedPicture>
          <GuidedPicture v-else :address="`github.com/${repository}/settings`" :caption="words.steps.branch.picture">
            <i style="width: 45%"></i>
            <div>Default branch</div>
            <div class="f">{{ branch?.actual }}</div>
            <div class="hot">⇄</div>
            <i style="width: 65%"></i>
          </GuidedPicture>
        </template>
      </GuidedStep>
      <GuidedEnd
        v-else
        :title="words.end"
        :say="skipped ? words.endWithout : undefined"
        :checked="guide.filter((id) => stateOf(id) === 'done').map((id) => ({ label: words.steps[id].short, text: okText(id) }))"
        @finish="close(true)"
      />
    </template>
  </GuidedSteps>
</template>
