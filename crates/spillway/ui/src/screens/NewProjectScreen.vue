<script setup lang="ts">
import { computed, onMounted, reactive, ref, useId, watch } from "vue";

import { usePerform } from "../actions";
import CopyButton from "../components/CopyButton.vue";
import type { DataClient } from "../data/client";
import type { Deployment, DeploymentOutcome, EnvironmentSnapshot } from "../data/types";
import { hasRole } from "../model";
import { href } from "../route";
import { text } from "../strings";

const props = defineProps<{ client: DataClient; environments: EnvironmentSnapshot[] }>();

/** `undefined`: not known yet. */
const login = ref<string | null | undefined>(undefined);
const form = reactive({
  kind: "new" as "new" | "existing",
  name: "",
  owner: "",
  repository: "",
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
const outcome = ref<DeploymentOutcome | null>(null);
const busy = ref(false);
const status = ref("");
const failure = ref<string | null>(null);
const id = useId();
const perform = usePerform();
const keyPage = computed(() => `https://github.com/${outcome.value?.repository}/settings/keys/new`);

const message = (error: unknown) => (error instanceof Error ? error.message : String(error));

async function readDeployments(): Promise<void> {
  try {
    unfinished.value = (await props.client.deployments()).filter((d) => d.next !== "done");
  } catch (error) {
    failure.value ??= message(error);
  }
}

async function run(call: () => Promise<DeploymentOutcome>): Promise<void> {
  if (busy.value) return;
  busy.value = true;
  failure.value = null;
  status.value = text.deploying;
  try {
    let done: DeploymentOutcome | null = null;
    await perform(async () => {
      done = await call();
    }, "");
    outcome.value = done;
    const { state, repository, environment } = done!;
    status.value = state === "done" ? text.deployed(repository, environment) : text.addKey(repository);
  } catch (error) {
    outcome.value = null;
    status.value = "";
    failure.value = message(error);
  } finally {
    await readDeployments();
    busy.value = false;
  }
}

function submit(): Promise<void> {
  const { kind, environment, name, owner, repository, visibility } = { ...form };
  return run(() =>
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
  run(() => props.client.deployProject(environment, repository));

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
  <p><a :href="href('projects')">{{ text.allProjectsBack }}</a></p>
  <p v-if="login === undefined" role="status">{{ text.githubChecking }}</p>
  <p v-else-if="login === null">
    {{ text.githubFirst }} <a :href="href('link-github')">{{ text.linkGithub }}</a>
  </p>
  <p v-else>{{ text.githubLinked(login) }}</p>

  <p role="status">{{ status }}</p>
  <p v-if="failure" role="alert" class="reason">{{ text.actionFailed(failure) }}</p>

  <section v-if="outcome" :aria-labelledby="`${id}-outcome`">
    <h2 :id="`${id}-outcome`">{{ outcome.repository }}</h2>
    <ul v-if="outcome.notes.length">
      <li v-for="(note, index) in outcome.notes" :key="index">{{ note }}</li>
    </ul>
    <p v-if="outcome.url">
      <code>{{ outcome.url }}</code> <CopyButton :value="outcome.url" />
    </p>
    <template v-if="outcome.key">
      <p v-if="outcome.key.old_fingerprint" class="reason">{{ text.deleteOldKey(outcome.key.old_fingerprint) }}</p>
      <dl>
        <dt>{{ text.keyPage }}</dt>
        <dd><code>{{ keyPage }}</code> <CopyButton :value="keyPage" :label="text.copyValue(keyPage)" /></dd>
        <dt>{{ text.keyTitle }}</dt>
        <dd>{{ outcome.key.title }}</dd>
        <dt>{{ text.publicKey }}</dt>
        <dd>
          <code>{{ outcome.key.public_key }}</code>
          <CopyButton :value="outcome.key.public_key" :label="text.copyValue(text.publicKey)" />
        </dd>
        <dt>{{ text.keyFingerprint }}</dt>
        <dd class="mono">{{ outcome.key.fingerprint }}</dd>
      </dl>
      <p>
        <button type="button" :aria-disabled="busy" @click="resume(outcome.environment, outcome.repository)">
          {{ text.keyAdded }}
        </button>
      </p>
    </template>
  </section>

  <template v-if="login">
    <p v-if="targets.length === 0" class="detail">{{ text.noTarget }}</p>
    <form v-else class="form" @submit.prevent="submit">
      <label :for="`${id}-kind`">{{ text.repositoryKind }}</label>
      <select :id="`${id}-kind`" v-model="form.kind">
        <option value="new">{{ text.newRepository }}</option>
        <option value="existing">{{ text.existingRepository }}</option>
      </select>

      <template v-if="form.kind === 'new'">
        <label :for="`${id}-name`">{{ text.repositoryName }}</label>
        <input :id="`${id}-name`" v-model="form.name" type="text" required maxlength="100" autocomplete="off" spellcheck="false" />
        <label :for="`${id}-owner`">{{ text.owner }}</label>
        <input :id="`${id}-owner`" v-model="form.owner" type="text" maxlength="100" autocomplete="off" spellcheck="false" />
        <label :for="`${id}-visibility`">{{ text.visibility }}</label>
        <select :id="`${id}-visibility`" v-model="form.visibility">
          <option value="private">{{ text.privateRepository }}</option>
          <option value="public">{{ text.publicRepository }}</option>
        </select>
        <p v-if="form.visibility === 'public'" class="reason">{{ text.publicWarning }}</p>
      </template>
      <template v-else>
        <label :for="`${id}-repository`">{{ text.repositoryPath }}</label>
        <input :id="`${id}-repository`" v-model="form.repository" type="text" required maxlength="201" autocomplete="off" spellcheck="false" />
      </template>

      <label :for="`${id}-environment`">{{ text.deployOn }}</label>
      <select :id="`${id}-environment`" v-model="form.environment">
        <option v-for="name in targets" :key="name" :value="name">{{ name }}</option>
      </select>

      <p><button type="submit" :aria-disabled="busy">{{ text.deploy }}</button></p>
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
      </li>
    </ul>
  </section>
</template>
