<script setup lang="ts">
// The first launch: three steps over the whole window, outside the shell.
import { computed, nextTick, onMounted, ref, useId, useTemplateRef, watch } from "vue";

import symbol from "../assets/symbol-on-dark.svg";
import BaseButton from "../components/BaseButton.vue";
import BaseCard from "../components/BaseCard.vue";
import SectionIcon from "../components/SectionIcon.vue";
import GithubApp from "../components/GithubApp.vue";
import StatusBadge from "../components/StatusBadge.vue";
import type { DataClient } from "../data/client";
import type { EnvironmentSnapshot, Settings, Welcome, WelcomeStep } from "../data/types";
import { setupSteps, useGithubSetup } from "../github-setup";
import { environmentName, hasRole, welcomeSteps as ids } from "../model";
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

const setup = useGithubSetup(props.client);
/** The linked account; `undefined`: being read; `null`: none. */
const { login, failure: unread, done: checkedSteps } = setup;
onMounted(() => {
  title.value?.focus();
  void setup.refresh();
});

/** Why a first project cannot be added yet. */
const blocked = computed(() => {
  const reasons: string[] = [];
  if (!props.environments.some((e) => e.name !== null && e.status === "ok" && hasRole(e, "dev"))) {
    reasons.push(text.needsEnvironment);
  }
  if (login.value === undefined) reasons.push(text.githubChecking);
  else if (login.value === null) reasons.push(unread.value?.text ?? text.needsGithub);
  return reasons.join(" ");
});

const at = computed(() => (props.step === "2" ? 1 : props.step === "3" ? 2 : 0));
const current = computed(() => ids[at.value]!);
const done = computed<Record<WelcomeStep, boolean>>(() => ({
  environment: props.environments.length > 1,
  github: checkedSteps.value.length === setupSteps.length,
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

/** Keeps where the operator is, until the end. Lost, it only opens elsewhere at the next start. */
async function leaveAt(step: WelcomeStep): Promise<void> {
  if (props.welcome.closed || props.welcome.step === step) return;
  await props.save({ welcome: { ...props.welcome, step } }).catch(() => {});
}

async function go(index: number): Promise<void> {
  if (busy.value) return;
  busy.value = true;
  failure.value = false;
  await leaveAt(ids[index]!);
  busy.value = false;
  replace(href("welcome", String(index + 1)));
}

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
  const { closed } = props.welcome;
  // In one write with the step that follows.
  if (await keep({ closed, skipped: passing(), ...(closed ? {} : { step: ids[next]! }) })) await go(next);
}

async function finish(skipped: WelcomeStep[]): Promise<void> {
  if (await keep({ closed: true, skipped })) location.hash = href("overview");
}
</script>

<template>
  <main class="wizard">
    <div class="wizard-scroll">
      <div class="wizard-inner">
        <div class="title-line">
          <!-- The title names the product. -->
          <img class="symbol" :src="symbol" alt="" />
          <h1 ref="title" tabindex="-1">{{ wizardText.title }}</h1>
          <BaseButton id="help-button" look="ghost" class="help-button" :name="text.helpName" :aria-expanded="help" :aria-controls="help ? 'help-panel' : undefined" @click="emit('help')">
            <SectionIcon screen="docs" />{{ text.help }}
          </BaseButton>
        </div>
        <p class="detail">{{ wizardText.about }}</p>
        <ol class="progress" :aria-label="wizardText.progress">
          <li v-for="(id, index) in ids" :key="id" :class="{ current: index === at, done: done[id] }" :aria-current="index === at ? 'step' : undefined">
            <span class="detail">{{ wizardText.step(index + 1) }}{{ note(id) ? ` · ${note(id)}` : "" }}</span>
            <span>{{ wizardText.steps[id].short }}</span>
          </li>
        </ol>

        <BaseCard :aria-labelledby="headingId">
          <h2 :id="headingId" ref="heading" tabindex="-1">{{ wizardText.steps[current].title }}</h2>
          <p class="detail">{{ wizardText.steps[current].detail }}</p>

          <template v-if="current === 'environment'">
            <ul class="known">
              <li v-for="environment in environments" :key="environmentName(environment)">
                <strong>{{ environmentName(environment) }}</strong>
                <StatusBadge :status="environment.status" />
              </li>
            </ul>
            <p><a class="btn" :href="href('add-environment')" @click="leaveAt('environment')">{{ text.addEnvironment }}</a></p>
          </template>

          <template v-else-if="current === 'github'">
            <p role="status">
              <template v-if="login === undefined">{{ text.githubChecking }}</template>
              <template v-else-if="login">{{ text.githubLinked(login) }}</template>
            </p>
            <GithubApp :client="client" heading="h3" :setup="setup" @finish="go(2)" />
          </template>

          <template v-else>
            <p v-if="blocked && !done.project">
              <BaseButton unavailable :aria-describedby="reasonId">{{ text.newProject }}</BaseButton>
              <span :id="reasonId" class="detail"> {{ blocked }}</span>
            </p>
            <p v-else><a class="btn" :href="href('new-project')">{{ text.newProject }}</a></p>
          </template>
        </BaseCard>

        <p v-if="failure" role="alert" class="reason">{{ text.saveFailed }}</p>
      </div>
    </div>
    <div class="step-bar">
      <p>
        <span class="back"><BaseButton v-if="at > 0" look="ghost" @click="go(at - 1)">{{ wizardText.previous }}</BaseButton></span>
        <template v-if="at < 2">
          <BaseButton v-if="!done[current]" look="ghost" @click="skip">{{ text.skipStep }}</BaseButton>
          <BaseButton look="primary" @click="go(at + 1)">{{ wizardText.next }}</BaseButton>
        </template>
        <template v-else>
          <BaseButton v-if="!done.project" look="ghost" @click="finish(passing())">{{ wizardText.finishWithout }}</BaseButton>
          <BaseButton look="primary" @click="finish([...welcome.skipped])">{{ wizardText.finish }}</BaseButton>
        </template>
      </p>
    </div>
  </main>
</template>
