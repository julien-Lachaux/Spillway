<script setup lang="ts">
import { computed, onMounted, ref, useId } from "vue";

import CopyButton from "../components/CopyButton.vue";
import type { DataClient } from "../data/client";
import type { EnvironmentSnapshot, Settings, Welcome, WelcomeStep } from "../data/types";
import { hasRole } from "../model";
import { href } from "../route";
import { text } from "../strings";

const props = defineProps<{
  client: DataClient;
  environments: EnvironmentSnapshot[];
  projects: number;
  welcome: Welcome;
  save: (change: Partial<Settings>) => Promise<void>;
}>();

/** The linked account; `undefined`: being read; `null`: none. */
const login = ref<string | null | undefined>(undefined);
const unread = ref<string | null>(null);
onMounted(async () => {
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

/** `null`: the view cannot tell yet whether it is done. */
const steps = computed(() => [
  {
    id: "environment" as const,
    done: props.environments.length > 1,
    place: "add-environment" as const,
    link: text.addEnvironment,
    blocked: "",
  },
  {
    id: "github" as const,
    done: login.value === undefined ? null : login.value !== null,
    place: "link-github" as const,
    link: text.linkGithub,
    blocked: "",
  },
  {
    id: "project" as const,
    done: props.projects > 0,
    place: "new-project" as const,
    link: text.newProject,
    blocked: blocked.value,
  },
]);

const skipped = (step: WelcomeStep) => props.welcome.skipped.includes(step);
const reasonId = useId();
const busy = ref(false);
const status = ref("");
const failure = ref(false);

async function keep(welcome: Welcome, said: string): Promise<boolean> {
  if (busy.value) return false;
  busy.value = true;
  failure.value = false;
  status.value = "";
  try {
    await props.save({ welcome });
    status.value = said;
    return true;
  } catch {
    failure.value = true;
    return false;
  } finally {
    busy.value = false;
  }
}

function toggle(step: WelcomeStep): Promise<boolean> {
  const title = text.welcomeSteps[step].title;
  const was = skipped(step);
  const others = props.welcome.skipped.filter((s) => s !== step);
  return keep(
    { closed: props.welcome.closed, skipped: was ? others : [...others, step] },
    was ? text.stepResumedSaid(title) : text.stepPassedSaid(title),
  );
}

async function finish(): Promise<void> {
  const welcome = { closed: true, skipped: [...props.welcome.skipped] };
  if (await keep(welcome, text.welcomeClosed)) location.hash = href("overview");
}
</script>

<template>
  <p>{{ text.welcomeAbout }}</p>
  <ol class="cards steps">
    <li v-for="step in steps" :key="step.id" class="card">
      <h2>{{ text.welcomeSteps[step.id].title }}</h2>
      <p v-if="step.done" class="detail">{{ text.stepDone }}</p>
      <p v-else-if="skipped(step.id)" class="detail">{{ text.stepSkipped }}</p>
      <p v-else-if="step.done === false" class="detail">{{ text.stepToDo }}</p>
      <template v-if="step.done || !skipped(step.id)">
        <p>{{ text.welcomeSteps[step.id].detail }}</p>
        <p v-if="step.blocked && !step.done">
          <button type="button" aria-disabled="true" :aria-describedby="reasonId">{{ step.link }}</button>
          <span :id="reasonId" class="detail"> {{ step.blocked }}</span>
        </p>
        <p v-else><a :href="href(step.place)">{{ step.link }}</a></p>
        <p>
          <code>{{ text.welcomeSteps[step.id].command }}</code>
          <CopyButton :value="text.welcomeSteps[step.id].command" />
        </p>
      </template>
      <!-- One button for both, so that the focus stays on it. -->
      <p v-if="!step.done">
        <button
          type="button"
          class="ghost"
          :aria-label="
            (skipped(step.id) ? text.resumeStepName : text.skipStepName)(text.welcomeSteps[step.id].title)
          "
          @click="toggle(step.id)"
        >
          {{ skipped(step.id) ? text.resumeStep : text.skipStep }}
        </button>
      </p>
    </li>
  </ol>
  <p role="status" class="detail">{{ status }}</p>
  <p v-if="failure" role="alert" class="reason">{{ text.saveFailed }}</p>
  <p class="actions">
    <button v-if="!welcome.closed" type="button" class="primary" @click="finish">{{ text.finishWelcome }}</button>
    <a :href="href('overview')">{{ text.toOverview }}</a>
  </p>
</template>
