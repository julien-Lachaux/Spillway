<script setup lang="ts">
// The first launch: three steps over the whole window, outside the shell.
import { computed, nextTick, onMounted, ref, useId, useTemplateRef, watch } from "vue";

import SectionIcon from "../components/SectionIcon.vue";
import GithubApp from "../components/GithubApp.vue";
import StatusBadge from "../components/StatusBadge.vue";
import type { DataClient } from "../data/client";
import type { EnvironmentSnapshot, Settings, Welcome, WelcomeStep } from "../data/types";
import { environmentName, hasRole } from "../model";
import { href, replace } from "../route";
import { text, wizardText } from "../strings";

const props = defineProps<{
  client: DataClient;
  environments: EnvironmentSnapshot[];
  projects: number;
  welcome: Welcome;
  save: (change: Partial<Settings>) => Promise<void>;
  /** The step of the address: leaving for one of its screens comes back to it. */
  step: string | null;
  /** Whether the help panel is open. */
  help: boolean;
}>();
const emit = defineEmits<{ help: [] }>();

/** The linked account; `undefined`: being read; `null`: none. */
const login = ref<string | null | undefined>(undefined);
const unread = ref<string | null>(null);
/** There is a GitHub App to link through. */
const ready = ref(false);
onMounted(async () => {
  title.value?.focus();
  try {
    login.value = await props.client.githubStatus();
  } catch (error) {
    unread.value = text.actionFailed(error instanceof Error ? error.message : String(error));
    login.value = null;
  }
});

/** Why a first project cannot be added yet. */
const blocked = computed(() => {
  const reasons: string[] = [];
  if (!props.environments.some((e) => e.name !== null && e.status === "ok" && hasRole(e, "dev"))) {
    reasons.push(text.needsEnvironment);
  }
  if (login.value === undefined) reasons.push(text.githubChecking);
  else if (login.value === null) reasons.push(unread.value ?? text.needsGithub);
  return reasons.join(" ");
});

const ids: WelcomeStep[] = ["environment", "github", "project"];
const at = computed(() => (props.step === "2" ? 1 : props.step === "3" ? 2 : 0));
const current = computed(() => ids[at.value]!);
const done = computed<Record<WelcomeStep, boolean>>(() => ({
  environment: props.environments.length > 1,
  github: !!login.value,
  project: props.projects > 0,
}));
const note = (step: WelcomeStep) =>
  done.value[step] ? wizardText.done : props.welcome.skipped.includes(step) ? wizardText.skipped : "";

const title = useTemplateRef("title");
const heading = useTemplateRef("heading");
const headingId = useId();
const reasonId = useId();
const busy = ref(false);
const failure = ref(false);

// The buttons of a step leave with it: the next one is announced by its title.
watch(at, async () => {
  await nextTick();
  heading.value?.focus();
});

const go = (index: number) => replace(href("welcome", String(index + 1)));

async function keep(welcome: Welcome): Promise<boolean> {
  if (busy.value) return false;
  busy.value = true;
  failure.value = false;
  try {
    await props.save({ welcome });
    return true;
  } catch {
    failure.value = true;
    return false;
  } finally {
    busy.value = false;
  }
}

/** The skipped steps, with this one if it is not done. */
const passing = () =>
  done.value[current.value] || props.welcome.skipped.includes(current.value)
    ? [...props.welcome.skipped]
    : [...props.welcome.skipped, current.value];

async function skip(): Promise<void> {
  const next = at.value + 1;
  if (await keep({ closed: props.welcome.closed, skipped: passing() })) go(next);
}

async function finish(skipped: WelcomeStep[]): Promise<void> {
  if (await keep({ closed: true, skipped })) location.hash = href("overview");
}
</script>

<template>
  <main class="wizard">
    <div class="wizard-inner">
      <div class="title-line">
        <h1 ref="title" tabindex="-1">{{ wizardText.title }}</h1>
        <button id="help-button" type="button" class="ghost help-button" :aria-label="text.helpName" :aria-expanded="help" :aria-controls="help ? 'help-panel' : undefined" @click="emit('help')">
          <SectionIcon screen="docs" />{{ text.help }}
        </button>
      </div>
      <p class="detail">{{ wizardText.about }}</p>
      <ol class="progress" :aria-label="wizardText.progress">
        <li v-for="(id, index) in ids" :key="id" :class="{ current: index === at, done: done[id] }" :aria-current="index === at ? 'step' : undefined">
          <span class="detail">{{ wizardText.step(index + 1) }}{{ note(id) ? ` · ${note(id)}` : "" }}</span>
          <span>{{ wizardText.steps[id].short }}</span>
        </li>
      </ol>

      <section class="card" :aria-labelledby="headingId">
        <h2 :id="headingId" ref="heading" tabindex="-1">{{ wizardText.steps[current].title }}</h2>
        <p class="detail">{{ wizardText.steps[current].detail }}</p>

        <template v-if="current === 'environment'">
          <ul class="known">
            <li v-for="environment in environments" :key="environmentName(environment)">
              <strong>{{ environmentName(environment) }}</strong>
              <StatusBadge :status="environment.status" />
            </li>
          </ul>
          <p><a class="btn" :href="href('add-environment')">{{ text.addEnvironment }}</a></p>
        </template>

        <template v-else-if="current === 'github'">
          <p v-if="login === undefined" role="status">{{ text.githubChecking }}</p>
          <p v-else-if="login">{{ text.githubLinked(login) }}</p>
          <template v-else>
            <GithubApp :client="client" heading="h3" @ready="ready = $event" />
            <p v-if="ready"><a class="btn" :href="href('link-github')">{{ text.linkGithub }}</a></p>
          </template>
          <p v-if="unread" role="alert" class="reason">{{ unread }}</p>
        </template>

        <template v-else>
          <p v-if="blocked && !done.project">
            <button type="button" aria-disabled="true" :aria-describedby="reasonId">{{ text.newProject }}</button>
            <span :id="reasonId" class="detail"> {{ blocked }}</span>
          </p>
          <p v-else><a class="btn" :href="href('new-project')">{{ text.newProject }}</a></p>
        </template>
      </section>

      <p v-if="failure" role="alert" class="reason">{{ text.saveFailed }}</p>
      <div class="wizard-foot">
        <button v-if="at > 0" type="button" class="ghost" @click="go(at - 1)">{{ wizardText.previous }}</button>
        <div class="actions">
          <template v-if="at < 2">
            <button v-if="!done[current]" type="button" class="ghost" @click="skip">{{ text.skipStep }}</button>
            <button type="button" class="primary" @click="go(at + 1)">{{ wizardText.next }}</button>
          </template>
          <template v-else>
            <button v-if="!done.project" type="button" class="ghost" @click="finish(passing())">{{ wizardText.finishWithout }}</button>
            <button type="button" class="primary" @click="finish([...welcome.skipped])">{{ wizardText.finish }}</button>
          </template>
        </div>
      </div>
    </div>
  </main>
</template>
