<script setup lang="ts">
import { computed, onMounted, onUnmounted, reactive, ref, useId, watch } from "vue";

import { usePerform } from "../actions";
import ActionButton from "../components/ActionButton.vue";
import CopyButton from "../components/CopyButton.vue";
import GithubRepositoryPicker from "../components/GithubRepositoryPicker.vue";
import SelectBox from "../components/SelectBox.vue";
import type { DataClient } from "../data/client";
import type { Deployment, DeploymentReady, DeploymentStep, EnvironmentSnapshot } from "../data/types";
import { hasRole } from "../model";
import { href } from "../route";
import ErrorHelp from "../documentation/ErrorHelp.vue";
import { deployText, text } from "../strings";

const props = defineProps<{
  client: DataClient;
  environments: EnvironmentSnapshot[];
  /** `owner/repo` to deploy, chosen on the page of its project; `existing`: not chosen yet. */
  repository: string | null;
}>();

const STEPS = ["adopt", "key", "clone", "workspace"] as const;

/** The deployment shown, and what its last step said. */
interface Shown extends DeploymentStep {
  failed: boolean;
}

/** `undefined`: not known yet. */
const login = ref<string | null | undefined>(undefined);
/** A repository has a slash: anything else only says that it exists already. */
const chosen = props.repository?.includes("/") ? props.repository : "";
const form = reactive({
  kind: (props.repository ? "existing" : "new") as "new" | "existing",
  name: "",
  owner: "",
  repository: chosen,
  visibility: "private" as "private" | "public",
  environment: "",
});
const targets = computed(() =>
  props.environments.flatMap((e) => (e.name !== null && e.status === "ok" && hasRole(e, "dev") ? [e.name] : [])),
);
watch(
  targets,
  (names) => {
    if (!names.includes(form.environment)) form.environment = names[0] ?? "";
  },
  { immediate: true },
);
const unfinished = ref<Deployment[]>([]);
const shown = ref<Shown | null>(null);
const busy = ref(false);
const status = ref("");
const failure = ref<string | null>(null);
const id = useId();
const perform = usePerform();
const keyPage = computed(() => `https://github.com/${shown.value?.repository}/settings/keys/new`);
/** A step is not started once the screen is left: the deployment is then resumed from here. */
let left = false;
onUnmounted(() => (left = true));

const message = (error: unknown) => (error instanceof Error ? error.message : String(error));

const stepsDone = computed(() => STEPS.filter((step) => stateOf(step) === "done").length);
const slots = (name: string) => {
  const found = props.environments.find((e) => e.name === name);
  return deployText.slots(name, found?.workspaces?.length ?? null, found?.info?.limits.max_workspaces ?? null);
};

function stateOf(step: (typeof STEPS)[number]): keyof typeof text.stepState {
  const one = shown.value!;
  const next = one.next === "done" ? STEPS.length : STEPS.indexOf(one.next);
  const at = STEPS.indexOf(step);
  if (at !== next) return at < next ? "done" : "pending";
  if (busy.value) return "running";
  if (one.failed) return "failed";
  return one.key ? "key" : "pending";
}

async function readDeployments(): Promise<void> {
  try {
    unfinished.value = (await props.client.deployments()).filter((d) => d.next !== "done");
  } catch (error) {
    failure.value ??= message(error);
  }
}

/** Runs the steps that are left, or with `once` the next one only, until one stops. */
async function steps(once: boolean): Promise<void> {
  const one = shown.value!;
  one.failed = false;
  one.key = null;
  failure.value = null;
  while (one.next !== "done" && !left) {
    status.value = text.stepRunning(text.stepName[one.next]);
    try {
      const done = await props.client.stepDeployment(one.environment, one.repository);
      Object.assign(one, done, { notes: [...one.notes, ...done.notes] });
    } catch (error) {
      one.failed = true;
      failure.value = message(error);
      status.value = "";
      return;
    }
    if (one.key) {
      status.value = text.addKey(one.repository);
      return;
    }
    if (once) break;
  }
  status.value =
    one.next === "done" ? text.deployed(one.repository, one.environment) : text.stepRetried;
}

/** One deployment at a time; the data is read again once it stops. */
async function run(work: () => Promise<void>): Promise<void> {
  if (busy.value) return;
  busy.value = true;
  failure.value = null;
  try {
    await perform(work, "");
  } catch (error) {
    status.value = "";
    failure.value = message(error);
  } finally {
    await readDeployments();
    busy.value = false;
  }
}

function start(begin: () => Promise<DeploymentReady>): Promise<void> {
  return run(async () => {
    shown.value = null;
    const ready = await begin();
    shown.value = { ...ready, key: null, url: null, failed: false };
    await steps(false);
  });
}

function submit(): Promise<void> {
  const { kind, environment, name, owner, repository, visibility } = { ...form };
  return start(() =>
    kind === "existing"
      ? props.client.deployProject(environment, repository.trim())
      : props.client.createProject({
          environment,
          name: name.trim(),
          ...(owner.trim() ? { owner: owner.trim() } : {}),
          public: visibility === "public",
        }),
  );
}

const resume = (environment: string, repository: string) =>
  start(() => props.client.deployProject(environment, repository));

async function abandon(environment: string, repository: string): Promise<void> {
  await props.client.abandonDeployment(environment, repository);
  if (shown.value?.environment === environment && shown.value.repository === repository) {
    shown.value = null;
    status.value = "";
    failure.value = null;
  }
  await readDeployments();
}

const confirmAbandon = (environment: string, repository: string) => ({
  title: text.abandonTitle(repository, environment),
  detail: text.abandonDetail,
});

onMounted(async () => {
  void readDeployments();
  try {
    login.value = await props.client.githubStatus();
  } catch (error) {
    failure.value = message(error);
    login.value = null;
  }
});
</script>

<template>
  <p v-if="login === undefined" role="status">{{ text.githubChecking }}</p>
  <p v-else-if="login === null">
    {{ text.githubFirst }} <a class="inline" :href="href('link-github')">{{ text.linkGithub }}</a>
  </p>
  <p v-else>{{ text.githubLinked(login) }}</p>

  <p role="status">{{ status }}</p>
  <p v-if="failure" role="alert" class="reason">{{ text.actionFailed(failure) }} <ErrorHelp :error="failure" /></p>

  <section v-if="shown" class="card deployment" :aria-labelledby="`${id}-shown`">
    <h2 :id="`${id}-shown`">{{ deployText.title(shown.repository, shown.environment) }}</h2>
    <p class="detail">{{ deployText.retriesAlone }}</p>
    <p>{{ deployText.count(stepsDone, STEPS.length) }}</p>
    <progress :max="STEPS.length" :value="stepsDone" :aria-label="deployText.progress"></progress>
    <ol class="stepper" :aria-label="text.steps">
      <li v-for="(step, index) in STEPS" :key="step" :data-state="stateOf(step)" :aria-current="step === shown.next ? 'step' : undefined">
        <span class="number" aria-hidden="true">{{ stateOf(step) === "done" ? "✓" : index + 1 }}</span>
        <span>
          <strong>{{ text.stepName[step] }}</strong>
          <span class="detail">{{ deployText.stepHelp[step] }}</span>
        </span>
        <span class="state" :class="{ reason: stateOf(step) === 'failed' }">{{ text.stepState[stateOf(step)] }}</span>
      </li>
    </ol>
    <ul v-if="shown.notes.length">
      <li v-for="(note, index) in shown.notes" :key="index">{{ note }}</li>
    </ul>
    <p v-if="shown.url">
      <code>{{ shown.url }}</code> <CopyButton :value="shown.url" />
    </p>
    <template v-if="shown.key">
      <p v-if="shown.key.old_fingerprint" class="reason">{{ text.deleteOldKey(shown.key.old_fingerprint) }}</p>
      <dl>
        <dt>{{ text.keyPage }}</dt>
        <dd><code>{{ keyPage }}</code> <CopyButton :value="keyPage" :label="text.copyValue(keyPage)" /></dd>
        <dt>{{ text.keyTitle }}</dt>
        <dd>{{ shown.key.title }}</dd>
        <dt>{{ text.publicKey }}</dt>
        <dd>
          <code>{{ shown.key.public_key }}</code>
          <CopyButton :value="shown.key.public_key" :label="text.copyValue(text.publicKey)" />
        </dd>
        <dt>{{ text.keyFingerprint }}</dt>
        <dd class="mono">{{ shown.key.fingerprint }}</dd>
      </dl>
    </template>
    <p v-if="shown.next !== 'done'">
      <button v-if="shown.key" type="button" class="primary" :aria-disabled="busy" @click="run(() => steps(false))">
        {{ text.keyAdded }}
      </button>
      <button v-else-if="shown.failed" type="button" class="primary" :aria-disabled="busy" @click="run(() => steps(true))">
        {{ text.retryStep }}
      </button>
      <button v-else-if="!busy" type="button" @click="run(() => steps(false))">
        {{ text.continueDeployment }}
      </button>
      <ActionButton
        v-if="!busy"
        :label="text.abandon"
        tone="danger"
        :done="text.abandoned"
        :confirm="confirmAbandon(shown.environment, shown.repository)"
        :action="() => abandon(shown!.environment, shown!.repository)"
      />
    </p>
  </section>

  <!-- A deployment under way has the screen to itself. -->
  <template v-if="login && (!shown || shown.next === 'done')">
    <p v-if="targets.length === 0" class="detail">{{ text.noTarget }}</p>
    <form v-else class="form" @submit.prevent="submit">
      <label :for="`${id}-kind`">{{ text.repositoryKind }}</label>
      <SelectBox
        :id="`${id}-kind`"
        v-model="form.kind"
        :options="[
          { value: 'new', label: text.newRepository },
          { value: 'existing', label: text.existingRepository },
        ]"
      />

      <template v-if="form.kind === 'new'">
        <label :for="`${id}-name`">{{ text.repositoryName }}</label>
        <input :id="`${id}-name`" v-model="form.name" type="text" required maxlength="100" autocomplete="off" spellcheck="false" />
        <label :for="`${id}-owner`">{{ text.owner }}</label>
        <input :id="`${id}-owner`" v-model="form.owner" type="text" maxlength="100" autocomplete="off" spellcheck="false" />
        <label :for="`${id}-visibility`">{{ text.visibility }}</label>
        <SelectBox
          :id="`${id}-visibility`"
          v-model="form.visibility"
          :options="[
            { value: 'private', label: text.privateRepository },
            { value: 'public', label: text.publicRepository },
          ]"
        />
        <p v-if="form.visibility === 'public'" class="reason">{{ text.publicWarning }}</p>
      </template>
      <template v-else>
        <GithubRepositoryPicker v-model="form.repository" :client="client" />
        <label :for="`${id}-repository`">{{ text.repositoryPath }}</label>
        <input :id="`${id}-repository`" v-model="form.repository" type="text" required maxlength="201" autocomplete="off" spellcheck="false" />
      </template>

      <label :for="`${id}-environment`">{{ text.deployOn }}</label>
      <SelectBox
        :id="`${id}-environment`"
        v-model="form.environment"
        :options="targets.map((name) => ({ value: name, label: slots(name) }))"
      />

      <p><button type="submit" class="primary" :aria-disabled="busy">{{ text.deploy }}</button></p>
    </form>
  </template>

  <section v-if="unfinished.length" :aria-labelledby="`${id}-unfinished`">
    <h2 :id="`${id}-unfinished`">{{ text.unfinished }}</h2>
    <ul>
      <li v-for="one in unfinished" :key="`${one.repository}@${one.environment}`">
        <code>{{ one.repository }}</code> · {{ one.environment }} · {{ text.nextStep[one.next] }}
        <button type="button" :aria-disabled="busy" @click="resume(one.environment, one.repository)">
          {{ text.resume(one.repository, one.environment) }}
        </button>
        <ActionButton
          v-if="!busy"
          :label="text.abandon"
        tone="danger"
          :name="text.abandonOne(one.repository, one.environment)"
          :done="text.abandoned"
          :confirm="confirmAbandon(one.environment, one.repository)"
          :action="() => abandon(one.environment, one.repository)"
        />
      </li>
    </ul>
  </section>
</template>
