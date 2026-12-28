<script setup lang="ts">
// A deployment, followed step by step. It goes on by itself, except where something is to be done
// on GitHub; left, it is resumed from here.
import { computed, onMounted, onUnmounted, ref } from "vue";

import { usePerform } from "../actions";
import ActionButton from "../components/ActionButton.vue";
import BaseBanner from "../components/BaseBanner.vue";
import BaseButton from "../components/BaseButton.vue";
import BaseCard from "../components/BaseCard.vue";
import DeployKeyGuide from "../components/DeployKeyGuide.vue";
import FormDialog from "../components/FormDialog.vue";
import ReadyAddress from "../components/ReadyAddress.vue";
import TechnicalDetail from "../components/TechnicalDetail.vue";
import WorkstationKey from "../components/WorkstationKey.vue";
import type { GuidedState } from "../components/GuidedStep.vue";
import type { DataClient } from "../data/client";
import type { Assigned, Deployment, DeploymentStep } from "../data/types";
import { CommandFailure, explain, type Explained } from "../failure";
import { href } from "../route";
import { briefText, checksText, deployText, ownKeyText, ownOrchestratorText, text } from "../strings";
import StateSign from "../components/StateSign.vue";

const props = defineProps<{ client: DataClient; environment: string; repository: string }>();

/** The repository is there before a deployment starts. */
const STEPS = ["repository", "adopt", "key", "clone", "workspace"] as const;
type Step = (typeof STEPS)[number];
/** Between two looks at the key once GitHub is open, and how many before saying it is not there. */
const POLL_MS = 5000;
const POLLS = 36;

const known = ref<Deployment | null | undefined>(undefined);
const next = ref<Deployment["next"]>("adopt");
const running = ref(false);
const failure = ref<(Explained & { code: string; subject: string | null }) | null>(null);
/** The passphrase of the key of the workstation is being asked. */
const opening = ref(false);
const notes = ref<string[]>([]);
const url = ref<string | null>(null);
/** What is to be decided before a workspace can start: the last step waits for it. */
const undecided = ref<string[]>([]);
/** Where the project went once deployed, or why nowhere: the deployment is done either way. */
const assigned = ref<Assigned | null>(null);
const unassigned = ref<Explained | null>(null);
/** The orchestrator of this workstation is what is missing: it can be started from here. */
const startable = computed(
  () =>
    (assigned.value !== null && assigned.value.orchestrator === null) ||
    (unassigned.value?.code === "orchestrator_stopped" && unassigned.value.subject === "local"),
);
async function startAndAssign(): Promise<void> {
  await props.client.startOrchestrator();
  await assign();
}
/** The key to add, kept while its guide is open even once GitHub accepts it. */
const key = ref<DeploymentStep["key"]>(null);
const guide = ref(false);
const guided = ref<GuidedState>("idle");
const guidedStatus = ref("");
const perform = usePerform();
let timer: ReturnType<typeof setTimeout> | undefined;
/** A step is not started once the screen is left. */
let left = false;
onUnmounted(() => {
  left = true;
  clearTimeout(timer);
});

const waitsForKey = computed(() => key.value !== null && guided.value !== "checked");
const done = computed(() => next.value === "done");
const count = computed(() => (done.value ? STEPS.length - (undecided.value.length ? 1 : 0) : STEPS.indexOf(next.value as Step)));

function stateOf(step: Step): keyof typeof deployText.state {
  const at = STEPS.indexOf(step);
  if (at !== count.value) return at < count.value ? "done" : "pending";
  if (waitsForKey.value) return "key";
  if (running.value) return "running";
  return failure.value ? "failed" : "pending";
}

const rail = computed(() =>
  STEPS.map((step, index) => ({
    id: step,
    label: deployText.step[step].name,
    // The write access of a key is only seen once it is used, by the clone: the guide stays on it.
    state:
      step === "key"
        ? guided.value === "checked"
          ? ("checked" as const)
          : ("current" as const)
        : index < STEPS.indexOf("key")
          ? ("checked" as const)
          : ("todo" as const),
  })),
);

/** Runs the next step, and keeps what it left. */
async function one(): Promise<DeploymentStep> {
  const step = await props.client.stepDeployment(props.environment, props.repository);
  next.value = step.next;
  notes.value.push(...step.notes);
  url.value = step.url;
  undecided.value = step.undecided;
  return step;
}

async function assign(): Promise<void> {
  unassigned.value = null;
  try {
    assigned.value = await props.client.assignProject(props.environment, props.repository);
  } catch (error) {
    unassigned.value = explain(error);
  }
}

/** Until one stops, or needs a hand. */
async function run(): Promise<void> {
  if (running.value || done.value) return;
  running.value = true;
  failure.value = null;
  key.value = null;
  guided.value = "idle";
  guidedStatus.value = "";
  try {
    // The data of the other screens is read again once it stops.
    await perform(async () => {
      while (next.value !== "done" && !left) {
        const step = await one();
        if (!step.key) continue;
        key.value = step.key;
        // Accepted, and the clone refused it: it cannot write.
        if (step.next === "clone") refuse(deployText.keyReadOnly);
        guide.value = true;
        return;
      }
      if (next.value === "done") await assign();
    }, "");
  } catch (error) {
    const known = error instanceof CommandFailure ? error : null;
    failure.value = { ...explain(error), code: known?.code ?? "", subject: known?.subject ?? null };
  } finally {
    running.value = false;
  }
}

const assigning = ref(false);
async function assignAgain(): Promise<void> {
  if (assigning.value) return;
  assigning.value = true;
  try {
    // The other screens read where the project is.
    await perform(assign, "");
  } finally {
    assigning.value = false;
  }
}

function refuse(why: string): void {
  guided.value = "failed";
  guidedStatus.value = why;
}

async function openGithub(): Promise<void> {
  const shown = key.value;
  if (!shown) return;
  clearTimeout(timer);
  guided.value = "waiting";
  guidedStatus.value = deployText.keyWaiting(props.environment);
  try {
    await navigator.clipboard.writeText(shown.public_key);
  } catch {
    guidedStatus.value = deployText.keyNotCopied;
  }
  try {
    await props.client.openGithubPage("deploy-key", props.repository);
  } catch (error) {
    refuse(explain(error).text);
    return;
  }
  look(POLLS);
}

/** Looks again until GitHub accepts the key, whether the guide is open or not. */
function look(leftToTry: number): void {
  clearTimeout(timer);
  timer = setTimeout(async () => {
    try {
      const step = await one();
      if (left || guided.value !== "waiting") return;
      if (step.key) {
        if (leftToTry > 1) look(leftToTry - 1);
        else refuse(step.next === "clone" ? deployText.keyReadOnly : deployText.keyNotFound(props.repository));
        return;
      }
      guided.value = "checked";
      guidedStatus.value = deployText.keyActive(props.environment);
      if (!guide.value) void run();
    } catch (error) {
      if (!left) refuse(explain(error).text);
    }
  }, POLL_MS);
}

function quit(): void {
  guide.value = false;
  if (guided.value === "checked") void run();
}

async function opened(): Promise<void> {
  opening.value = false;
  await run();
}

async function abandon(): Promise<void> {
  clearTimeout(timer);
  await props.client.abandonDeployment(props.environment, props.repository);
  location.hash = href("projects");
}

onMounted(async () => {
  try {
    const all = await props.client.deployments();
    known.value = all.find((d) => d.environment === props.environment && d.repository === props.repository) ?? null;
  } catch (error) {
    failure.value = { ...explain(error), code: "", subject: null };
    return;
  }
  if (!known.value || left) return;
  next.value = known.value.next;
  await run();
});
</script>

<template>
  <p v-if="known === undefined && !failure" role="status">{{ text.loading }}</p>
  <p v-else-if="known === null">{{ deployText.unknown }} <a class="inline" :href="href('projects')">{{ text.sections.projects }}</a></p>

  <BaseBanner v-if="waitsForKey" split severity="warning">
    <p><strong>{{ deployText.handTitle }}</strong> {{ deployText.handDetail(environment, repository) }}</p>
    <BaseButton look="primary" @click="guide = true">{{ deployText.addKey }}</BaseButton>
  </BaseBanner>
  <BaseBanner v-if="failure" role="alert">
    <p><strong v-if="known">{{ deployText.failedAt(deployText.step[STEPS[count]!].name) }}</strong> {{ failure.text }}</p>
    <p v-if="failure.detail"><TechnicalDetail :words="failure.detail" /></p>
  </BaseBanner>
  <ReadyAddress v-if="done && url" :title="deployText.doneTitle" :url="url">
    {{ deployText.doneDetail(repository, environment, true) }}<template v-if="assigned">{{ " " }}{{ deployText.assigned(assigned) }}</template>
    <template #more><a class="btn ghost" :href="href('projects')">{{ deployText.seeProjects }}</a></template>
  </ReadyAddress>
  <BaseBanner v-else-if="done" split severity="info">
    <p><strong>{{ deployText.doneTitle }}</strong> {{ deployText.doneDetail(repository, environment, false) }}<template v-if="assigned">{{ " " }}{{ deployText.assigned(assigned) }}</template></p>
    <a class="btn primary" :href="href('projects')">{{ deployText.seeProjects }}</a>
  </BaseBanner>

  <BaseBanner v-if="done && undecided.length" split severity="warning">
    <p><strong>{{ deployText.noWorkspace }}</strong> {{ deployText.undecided(undecided) }}</p>
    <a class="btn primary" :href="href('brief', repository)">{{ briefText.complete }}</a>
  </BaseBanner>
  <BaseBanner v-if="done && startable" split severity="warning">
    <p><strong>{{ deployText.notAssigned }}</strong> {{ deployText.startDetail }}</p>
    <ActionButton :label="deployText.startAndAssign" :done="ownOrchestratorText.started" tone="primary" :action="startAndAssign" />
  </BaseBanner>
  <BaseBanner v-else-if="done && unassigned" split severity="warning" role="alert">
    <div>
      <p><strong>{{ deployText.notAssigned }}</strong> {{ unassigned.text }}</p>
      <p v-if="unassigned.detail"><TechnicalDetail :words="unassigned.detail" /></p>
    </div>
    <BaseButton :unavailable="assigning" @click="assignAgain">{{ deployText.assignAgain }}</BaseButton>
  </BaseBanner>

  <BaseCard v-if="known" class="deployment">
    <p class="split">
      <span>{{ deployText.count(count, STEPS.length) }}</span>
      <span role="status" class="detail">{{ done ? deployText.over : failure ? deployText.stopped : waitsForKey ? deployText.waiting : deployText.running(deployText.step[STEPS[count] ?? "workspace"].name) }}</span>
    </p>
    <progress :max="STEPS.length" :value="count" :aria-label="deployText.progress"></progress>
    <ol class="stepper" :aria-label="text.steps">
      <li v-for="(step, index) in STEPS" :key="step" :data-state="stateOf(step)" :aria-current="!done && index === count ? 'step' : undefined">
        <span class="number" aria-hidden="true">
          <span v-if="stateOf(step) === 'running'" class="spinner"></span>
          <StateSign v-else-if="stateOf(step) === 'failed'" level="danger" />
          <template v-else>{{ stateOf(step) === "done" ? "✓" : index + 1 }}</template>
        </span>
        <span>
          <strong>{{ deployText.step[step].name }}</strong>
          <span class="detail">{{ deployText.step[step].about }}</span>
        </span>
        <span class="state" :class="{ reason: stateOf(step) === 'failed' }">{{ deployText.state[stateOf(step)] }}</span>
      </li>
    </ol>
    <details v-if="notes.length">
      <summary>{{ deployText.notes }}</summary>
      <ul><li v-for="(note, index) in notes" :key="index">{{ note }}</li></ul>
    </details>
  </BaseCard>

  <div v-if="known && !done && !running" class="actions">
    <BaseButton v-if="failure?.code === 'git_key_locked'" look="primary" @click="opening = true">{{ checksText.openKey }}</BaseButton>
    <BaseButton v-else-if="failure" look="primary" @click="run">{{ deployText.retry(count + 1) }}</BaseButton>
    <ActionButton
      :label="deployText.abandon"
      tone="danger"
      :done="text.abandoned"
      :confirm="{ title: text.abandonTitle(repository, environment), detail: text.abandonDetail, action: text.abandon }"
      :action="abandon"
    />
    <span class="detail">{{ deployText.kept }}</span>
  </div>

  <FormDialog v-if="opening && failure" :title="ownKeyText.title.open" @close="opening = false">
    <WorkstationKey :client="client" task="open" :file="failure.subject" titled @back="opening = false" @done="opened" />
  </FormDialog>

  <DeployKeyGuide
    v-if="guide && key"
    :client="client"
    :repository="repository"
    :environment="environment"
    :shown="key"
    :steps="rail"
    :state="guided"
    :status="guidedStatus"
    @quit="quit"
    @open="openGithub"
    @next="quit"
  />
</template>
