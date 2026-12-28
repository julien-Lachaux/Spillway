<script setup lang="ts">
// From a reviewed task to its pull request, then what becomes of it. Only this workstation sends,
// and only a click starts it. The publication goes on when the operator looks at another screen:
// coming back shows where it is.
import { computed, nextTick, onUnmounted, ref, shallowRef, useTemplateRef, watch } from "vue";

import { usePerform } from "../actions";
import type { DataClient } from "../data/client";
import type { EnvironmentSnapshot, Publication, TrackedTask } from "../data/types";
import { CommandFailure, explain, type Explained } from "../failure";
import { shortTime } from "../format";
import { executionEnvironment, phaseOf } from "../model";
import { explainStop, pullRequestUrl, STEPS } from "../publication";
import { checksText, ownKeyText, publishText as words, text } from "../strings";
import ActionButton from "./ActionButton.vue";
import BaseBanner from "./BaseBanner.vue";
import BaseButton from "./BaseButton.vue";
import BaseCard from "./BaseCard.vue";
import FailureNote from "./FailureNote.vue";
import FormDialog from "./FormDialog.vue";
import PublishDialog from "./PublishDialog.vue";
import WorkstationKey from "./WorkstationKey.vue";
import StateSign from "./StateSign.vue";

/** How often the step at work is read. */
const POLL_MS = 1000;

const props = defineProps<{
  client: DataClient;
  tracked: TrackedTask;
  environments: EnvironmentSnapshot[];
  /** The orchestrator answers. */
  reachable: boolean;
}>();

const perform = usePerform();
const heading = useTemplateRef<HTMLElement>("heading");
const next = useTemplateRef<InstanceType<typeof BaseButton>>("next");
const publication = shallowRef<Publication | null>(null);
const asking = ref(false);
/** The passphrase of the key of this workstation is asked for. */
const opening = ref(false);
/** What was last sent, for another try. Without a commit, the summary comes first. */
const title = ref("");
const commit = ref("");
const checking = ref(false);
const seen = ref("");
const failure = shallowRef<Explained | null>(null);

const task = computed(() => props.tracked.task);
const phase = computed(() => phaseOf(task.value));
const place = computed(() => words.place(executionEnvironment(props.tracked)));
const number = computed(() => task.value.pull_request?.number ?? 0);
const url = computed(() => pullRequestUrl(props.tracked, props.environments));
const stop = computed(() => publication.value && explainStop(publication.value));

let timer: ReturnType<typeof setTimeout> | undefined;
/** Raised when the task shown is another one: late answers are then dropped. */
let round = 0;
onUnmounted(() => {
  round++;
  clearTimeout(timer);
});

const read = () => props.client.publication(props.tracked.orchestrator, task.value.id);

function follow(mine: number, ended?: () => Promise<void>): void {
  clearTimeout(timer);
  timer = setTimeout(async () => {
    const found = await read().catch(() => publication.value);
    if (mine !== round) return;
    if (found && !found.failure) {
      publication.value = found;
      follow(mine, ended);
    } else if (ended) {
      publication.value = found;
      await ended();
    }
  }, POLL_MS);
}

watch(
  () => `${props.tracked.orchestrator}/${task.value.id}`,
  async () => {
    const mine = ++round;
    publication.value = null;
    failure.value = null;
    seen.value = "";
    title.value = task.value.title;
    commit.value = "";
    opening.value = false;
    if (phase.value === "ready") {
      const found = await read().catch(() => null);
      if (mine !== round || !found) return;
      publication.value = found;
      // Started before this screen was opened: its end changes the task.
      if (!found.failure) follow(mine, () => perform(async () => {}, ""));
    } else if (phase.value && props.reachable) {
      // Merged, closed or opened again since: GitHub is asked once, and a silence says nothing.
      const known = task.value.pull_request?.state;
      const found = await props.client.syncTask(props.tracked.orchestrator, task.value.id).catch(() => null);
      if (mine === round && found && found.state !== known) await perform(async () => {}, "");
    }
  },
  { immediate: true },
);

async function publish(wanted: string, shown: string): Promise<void> {
  if (publication.value && !publication.value.failure) return;
  asking.value = false;
  title.value = wanted;
  commit.value = shown;
  const mine = round;
  publication.value = { step: "fetch", failure: null };
  follow(mine);
  await nextTick();
  heading.value?.focus();
  let opened = 0;
  try {
    await perform(
      async () =>
        void (opened = await props.client.publishTask(props.tracked.orchestrator, task.value.id, wanted, shown)),
      () => words.opened(opened),
    );
    if (mine !== round) return;
    publication.value = null;
    await nextTick();
    heading.value?.focus();
  } catch (error) {
    if (mine !== round) return;
    const found = await read().catch(() => null);
    if (mine !== round) return;
    // Refused before it started: the core has nothing to tell of it.
    const code = error instanceof CommandFailure ? error.code : "";
    const said = error instanceof Error ? error.message : String(error);
    publication.value = found?.failure ? found : { step: "fetch", failure: { code, subject: null, output: [said] } };
    await nextTick();
    next.value?.focus();
  } finally {
    if (mine === round) clearTimeout(timer);
  }
}

/** Never sends a commit that was not shown. */
function again(): void {
  opening.value = false;
  if (stop.value?.next !== "recap" && commit.value) void publish(title.value, commit.value);
  else asking.value = true;
}

const busy = ref(false);
async function reviewAgain(): Promise<void> {
  if (busy.value) return;
  busy.value = true;
  failure.value = null;
  try {
    await perform(
      () => props.client.reviewTaskAgain(props.tracked.orchestrator, task.value.id),
      words.reviewAsked,
    );
    publication.value = null;
  } catch (error) {
    failure.value = explain(error);
  } finally {
    busy.value = false;
  }
}

async function check(): Promise<void> {
  if (checking.value) return;
  checking.value = true;
  failure.value = null;
  seen.value = "";
  const mine = round;
  let state = "open";
  try {
    await perform(
      async () => void (state = (await props.client.syncTask(props.tracked.orchestrator, task.value.id)).state),
      () => (state === "merged" ? words.merged(number.value) : ""),
    );
    if (mine !== round) return;
    if (state === "open") seen.value = words.stillOpen(shortTime(new Date().toISOString()));
    else {
      await nextTick();
      heading.value?.focus();
    }
  } catch (error) {
    failure.value = explain(error);
  } finally {
    checking.value = false;
  }
}

function stateOf(index: number): "good" | "failed" | "waiting" | "running" {
  const at = STEPS.indexOf(publication.value!.step);
  if (index !== at) return index < at ? "good" : "waiting";
  return stop.value ? "failed" : "running";
}
</script>

<template>
  <BaseCard v-if="publication" class="publish" aria-labelledby="publish-title">
    <h2 id="publish-title" ref="heading" tabindex="-1">{{ stop ? words.stopped : words.running }}</h2>
    <ol class="preflight">
      <li v-for="(step, index) in STEPS" :key="step" :data-state="stateOf(index)">
        <span class="mark" aria-hidden="true">
          <span v-if="stateOf(index) === 'running'" class="spinner"></span>
          <StateSign v-else-if="stateOf(index) === 'failed'" level="danger" />
          <template v-else>{{ words.mark[stateOf(index)] }}</template>
        </span>
        <div>
          {{ words.step(step, place) }}<span class="visually-hidden"> : {{ words.state[stateOf(index)] }}</span>
        </div>
      </li>
    </ol>
    <p role="status" class="visually-hidden">{{ stop ? "" : words.step(publication.step, place) }}</p>
    <template v-if="stop">
      <p role="alert" class="reason">{{ stop.text }}</p>
      <template v-if="stop.output">
        <p class="detail" aria-hidden="true">{{ stop.output.label }}</p>
        <pre class="log" tabindex="0" role="region" :aria-label="stop.output.label">{{ stop.output.lines.join("\n") }}</pre>
      </template>
      <p v-if="reachable" class="publish-actions">
        <BaseButton v-if="stop.next === 'review'" ref="next" look="primary" :unavailable="busy" @click="reviewAgain">
          {{ words.reviewAgain }}
        </BaseButton>
        <BaseButton v-else-if="stop.next === 'key'" ref="next" look="primary" @click="opening = true">
          {{ checksText.openKey }}
        </BaseButton>
        <BaseButton v-else ref="next" look="primary" @click="again">
          {{ stop.next === "recap" ? words.recapAgain : words.retry }}
        </BaseButton>
      </p>
      <p v-if="failure"><FailureNote :failure="failure" /></p>
    </template>
  </BaseCard>

  <BaseBanner v-else-if="phase === 'ready'" split severity="ok">
    <div>
      <p><strong>{{ words.readyTitle }}</strong></p>
      <p>{{ words.ready(place) }}</p>
    </div>
    <BaseButton v-if="reachable" look="primary" @click="asking = true">{{ words.open }}</BaseButton>
  </BaseBanner>

  <BaseCard v-else-if="phase === 'open'" class="publish" aria-labelledby="publish-title">
    <h2 id="publish-title" ref="heading" tabindex="-1">{{ words.openTitle(number) }}</h2>
    <p>{{ words.openDetail }}</p>
    <p class="publish-actions">
      <a v-if="url" class="btn" :href="url" target="_blank" rel="noreferrer">{{ words.link }}<span aria-hidden="true"> ↗</span></a>
      <BaseButton v-if="reachable" :unavailable="checking" @click="check">{{ words.check }}</BaseButton>
    </p>
    <p role="status" class="detail">{{ checking ? words.checking : seen }}</p>
    <p v-if="failure"><FailureNote :failure="failure" /></p>
  </BaseCard>

  <BaseCard v-else-if="phase === 'closed'" class="publish" aria-labelledby="publish-title">
    <h2 id="publish-title" ref="heading" tabindex="-1">{{ words.closedTitle(number) }}</h2>
    <p>{{ words.closedDetail }}</p>
    <p v-if="reachable" class="publish-actions">
      <ActionButton
        :label="words.finish"
        :done="words.finished"
        :action="() => client.finishTask(tracked.orchestrator, task.id)"
      />
      <ActionButton
        :label="text.stopTask"
        tone="danger"
        :done="text.stopped"
        :confirm="{ title: text.stopTitle(task.title), detail: text.stopDetail }"
        :action="() => client.stopTask(tracked.orchestrator, task.id)"
      />
    </p>
    <p class="detail">
      <a v-if="url" class="inline" :href="url" target="_blank" rel="noreferrer">{{ words.reopen }}</a>
      <template v-else>{{ words.reopen }}</template>
    </p>
  </BaseCard>

  <FormDialog v-if="opening && publication?.failure" :title="ownKeyText.title.open" @close="opening = false">
    <WorkstationKey
      :client="client"
      task="open"
      :file="publication.failure.subject"
      titled
      @back="opening = false"
      @done="again"
    />
  </FormDialog>

  <PublishDialog
    v-if="asking"
    :title="task.title"
    :read="() => client.publicationRecap(tracked.orchestrator, task.id)"
    @close="asking = false" @publish="publish"
  />
</template>

<style scoped>
.publish {
  display: grid;
  gap: 10px;
  margin-bottom: 12px;
}

.publish h2,
.publish p {
  margin: 0;
}

.publish [role="status"]:empty {
  display: none;
}

.publish-actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
}
</style>
