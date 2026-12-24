<script setup lang="ts">
import { computed } from "vue";

import CopyButton from "../components/CopyButton.vue";
import type { EnvironmentSnapshot } from "../data/types";
import { href } from "../route";
import { text } from "../strings";

const props = defineProps<{ environments: EnvironmentSnapshot[]; projects: number }>();

/** `null`: the view cannot tell whether it is done. */
const steps = computed(() => [
  { ...text.welcomeSteps.environment, done: props.environments.length > 1, place: "add-environment" as const, link: text.addEnvironment },
  { ...text.welcomeSteps.github, done: null, place: "link-github" as const, link: text.linkGithub },
  { ...text.welcomeSteps.project, done: props.projects > 0, place: "new-project" as const, link: text.newProject },
]);
</script>

<template>
  <p>{{ text.welcomeAbout }}</p>
  <ol class="cards steps">
    <li v-for="step in steps" :key="step.title" class="card">
      <h2>{{ step.title }}</h2>
      <p v-if="step.done !== null" class="detail">{{ step.done ? text.stepDone : text.stepToDo }}</p>
      <p>{{ step.detail }}</p>
      <p><a :href="href(step.place)">{{ step.link }}</a></p>
      <p><code>{{ step.command }}</code> <CopyButton :value="step.command" /></p>
    </li>
  </ol>
  <p><a :href="href('overview')">{{ text.toOverview }}</a></p>
</template>
