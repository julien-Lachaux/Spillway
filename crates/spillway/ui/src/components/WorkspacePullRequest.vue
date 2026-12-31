<script setup lang="ts">
// From the branch of a workspace to its pull request, then what becomes of it. For work done by
// hand: a task publishes its own, once reviewed. Only a click sends something, after a summary.
import { computed, nextTick, onMounted, onUnmounted, ref, shallowRef, useTemplateRef } from "vue";

import { usePerform } from "../actions";
import { useRemoval } from "../approvals";
import type { DataClient } from "../data/client";
import type { Publication, TrackedTask, Workspace } from "../data/types";
import { CommandFailure } from "../failure";
import { comparePage, useGithub } from "../github";
import { useLoad } from "../load";
import { explainStop, STEPS } from "../publication";
import { href } from "../route";
import { branchText as words, checksText, ownKeyText, publishText, text, workspaceText } from "../strings";
import ActionButton from "./ActionButton.vue";
import BaseButton from "./BaseButton.vue";
import BaseCard from "./BaseCard.vue";
import FormDialog from "./FormDialog.vue";
import PublishDialog from "./PublishDialog.vue";
import PullRequestLink from "./PullRequestLink.vue";
import StateSign from "./StateSign.vue";
import WorkstationKey from "./WorkstationKey.vue";

const POLL_MS = 1000;

/** One per workspace: it is keyed by it. */
const props = defineProps<{
  client: DataClient;
  environment: string;
  workspace: Workspace;
  /** The task at work in it: the task reviews and publishes this work. */
  task: TrackedTask | null;
  /** The environments whose tasks could not all be read. */
  unread: string[];
}>();

const perform = usePerform();
const removal = useRemoval();
const github = useGithub();
const heading = useTemplateRef<HTMLElement>("heading");
const branch = useLoad(() => props.client.workspaceBranch(props.environment, props.workspace.slug));
const repository = computed(() => github.repository(props.environment, props.workspace.project));
const onGithub = computed(() => github.workspace(props.environment, props.workspace.slug));
const request = computed(() => onGithub.value?.pull_request ?? null);
const publication = shallowRef<Publication | null>(null);
const stop = computed(() => {
  const found = publication.value && explainStop(publication.value);
  // Nobody reviews this work again: the summary is read again, with its new commits.
  return found?.next === "review"
    ? { ...found, text: found.output ? words.checkFailed : words.moved, next: "recap" as const }
    : found;
});
/** What stopped the last try no longer matters once a pull request is open, or a task at work. */
const shown = computed(() => {
  const open = request.value?.state === "open" || request.value?.state === "draft";
  return stop.value && (open || props.task) ? null : publication.value;
});
const forbidden = computed(() => publication.value?.failure?.code === "github_forbidden");
const compare = computed(() => {
  const found = branch.value;
  // The branch is sent before the pull request is asked for.
  const there = found?.pushed || publication.value?.step === "pull_request";
  return found && there ? comparePage(found.repository, found.base, found.branch) : null;
});
/** The branch went on after its merge. */
const wentOn = computed(
  () => request.value?.state === "merged" && !!branch.value && branch.value.commit !== request.value.commit,
);
/** A pull request that is over leaves room for another one. */
const canCreate = computed(() => request.value === null || request.value.state === "closed" || wentOn.value);
const isBase = computed(() => !!branch.value && branch.value.branch === branch.value.base);

const asking = ref(false);
const opening = ref(false);
const title = ref("");
const commit = ref("");

let timer: ReturnType<typeof setInterval> | undefined;
function settle(): void {
  clearInterval(timer);
  timer = undefined;
}
onUnmounted(settle);
const read = () => props.client.workspacePublication(props.environment, props.workspace.slug).catch(() => null);
/** An answer that comes once it is over is dropped. */
function follow(told: (found: Publication | null) => void): void {
  settle();
  const mine = setInterval(async () => {
    const found = await read();
    if (timer === mine) told(found);
  }, POLL_MS);
  timer = mine;
}

/** The publication goes on when the operator looks at another screen: coming back shows where it is. */
onMounted(async () => {
  const found = await read();
  if (!found || publication.value) return;
  publication.value = found;
  if (found.failure) return;
  follow((now) => {
    publication.value = now;
    if (now && !now.failure) return;
    settle();
    void perform(async () => {}, "");
  });
});

async function publish(wanted: string, shown: string): Promise<void> {
  if (publication.value && !publication.value.failure) return;
  asking.value = false;
  title.value = wanted;
  commit.value = shown;
  publication.value = { step: "fetch", failure: null };
  const { client, environment, workspace } = props;
  follow((found) => (publication.value = found ?? publication.value));
  await nextTick();
  heading.value?.focus();
  let number = 0;
  try {
    await perform(
      async () => void (number = await client.publishWorkspace(environment, workspace.slug, wanted, shown)),
      () => publishText.opened(number),
    );
    settle();
    publication.value = null;
  } catch (error) {
    settle();
    const found = await read();
    // Refused before it started: the core has nothing to tell of it.
    const code = error instanceof CommandFailure ? error.code : "";
    const said = error instanceof Error ? error.message : String(error);
    publication.value = found?.failure ? found : { step: "fetch", failure: { code, subject: null, output: [said] } };
  }
  await nextTick();
  heading.value?.focus();
}

function again(): void {
  opening.value = false;
  // Never sends a commit that was not shown.
  if (stop.value?.next === "recap" || !commit.value) asking.value = true;
  else void publish(title.value, commit.value);
}

function stateOf(index: number): "good" | "failed" | "waiting" | "running" {
  const at = STEPS.indexOf(publication.value!.step);
  if (index !== at) return index < at ? "good" : "waiting";
  return stop.value ? "failed" : "running";
}
</script>

<template>
  <BaseCard v-if="repository" class="publish" aria-labelledby="workspace-pull-request">
    <template v-if="shown">
      <h2 id="workspace-pull-request" ref="heading" tabindex="-1">{{ stop ? words.stopped : words.running }}</h2>
      <ol class="preflight">
        <li v-for="(step, index) in STEPS" :key="step" :data-state="stateOf(index)">
          <span class="mark" aria-hidden="true">
            <span v-if="stateOf(index) === 'running'" class="spinner"></span>
            <StateSign v-else-if="stateOf(index) === 'failed'" level="danger" />
            <template v-else>{{ publishText.mark[stateOf(index)] }}</template>
          </span>
          <div>
            {{ step === "verify" ? words.verify : publishText.step(step, publishText.place(environment)) }}<span class="visually-hidden"> : {{ publishText.state[stateOf(index)] }}</span>
          </div>
        </li>
      </ol>
      <template v-if="stop">
        <p role="alert" class="reason">{{ stop.text }}</p>
        <p v-if="forbidden">{{ words.permission }}</p>
        <pre v-if="stop.output" class="log" tabindex="0" role="region" :aria-label="stop.output.label">{{ stop.output.lines.join("\n") }}</pre>
        <p class="publish-actions">
          <BaseButton v-if="stop.next === 'key'" @click="opening = true">{{ checksText.openKey }}</BaseButton>
          <template v-else>
            <ActionButton
              v-if="forbidden"
              :label="`${words.permissions} ↗`"
              done=""
              :action="() => client.openGithubPage('permissions')"
            />
            <a v-if="compare" class="btn" :href="compare" target="_blank" rel="noreferrer">{{ words.compare }}<span aria-hidden="true">&nbsp;↗</span></a>
            <BaseButton @click="again">{{ stop.next === "recap" ? publishText.recapAgain : publishText.retry }}</BaseButton>
          </template>
        </p>
      </template>
    </template>

    <template v-else>
      <h2 id="workspace-pull-request" ref="heading" tabindex="-1">{{ words.title }}</h2>
      <template v-if="request">
        <p class="request"><PullRequestLink :repository="repository" :request="request" /> <span>{{ request.title }}</span></p>
        <p v-if="!task || request.state !== 'closed'" class="detail">{{ wentOn ? words.wentOn : words.detail[request.state] }}</p>
        <p v-if="request.state === 'merged' && branch?.uncommitted" class="reason">{{ words.keeps(branch.uncommitted) }}</p>
      </template>
      <p v-if="task && canCreate">{{ words.byTask }} <a class="inline" :href="href('tasks', `${task.orchestrator}/${task.task.id}`)">{{ words.seeTask }}</a></p>
      <template v-if="canCreate && !task">
        <p v-if="branch === undefined" role="status" class="detail">{{ words.loading }}</p>
        <p v-else-if="branch === null" class="detail">{{ words.unknown }}</p>
        <p v-else-if="isBase">{{ words.onBase(branch.base) }}</p>
        <template v-else-if="branch.commits === 0">
          <p>{{ words.nothing(branch.base) }} <template v-if="branch.uncommitted !== 0">{{ words.commitFirst }}</template></p>
        </template>
        <template v-else>
          <p>
            <template v-if="!request">{{ onGithub ? words.none : words.notRead }}</template>{{ " " }}
            <template v-if="branch.commits !== null">{{ words.ahead(branch.commits, branch.base) }}</template>{{ " " }}
            <template v-if="branch.pushed !== null">{{ branch.pushed ? words.pushed : onGithub?.branch ? words.behind : words.notPushed }}</template>
          </p>
          <p v-if="branch.uncommitted !== 0" class="caution"><StateSign level="warning" /> {{ words.uncommitted(branch.uncommitted) }}</p>
          <p v-if="unread.length" class="caution"><StateSign level="warning" /> {{ words.unread(unread.join(", ")) }}</p>
        </template>
      </template>
      <p v-if="request?.state === 'merged' && branch && !wentOn && branch.uncommitted === 0" class="publish-actions">
        <ActionButton
          :label="workspaceText.removeDone"
          :name="workspaceText.removeDone"
          :done="text.removed(workspace.slug)"
          :confirm="removal(environment, workspace.slug)"
          tone="danger"
          :action="() => client.workspaceDownMerged(environment, workspace.slug)"
        />
      </p>
      <p v-if="canCreate && !task && branch && !isBase && branch.commits !== 0" class="publish-actions">
        <BaseButton @click="asking = true">{{ words.create }}</BaseButton>
      </p>
    </template>
  </BaseCard>

  <FormDialog v-if="opening && publication?.failure" :title="ownKeyText.title.open" @close="opening = false">
    <WorkstationKey :client="client" task="open" :file="publication.failure.subject" titled @back="opening = false" @done="again" />
  </FormDialog>
  <PublishDialog
    v-if="asking && branch"
    :title="title || branch.subject"
    :read="() => client.workspaceBranch(environment, workspace.slug)"
    unreviewed
    @close="asking = false"
    @publish="publish"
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

.publish-actions,
.request {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
}

.caution {
  color: var(--color-warning);
}
</style>
