<script setup lang="ts">
import { onMounted } from "vue";

import GithubApp from "../components/GithubApp.vue";
import type { DataClient } from "../data/client";
import { useGithubSetup } from "../github-setup";
import { href } from "../route";
import { text } from "../strings";

const props = defineProps<{ client: DataClient }>();

const setup = useGithubSetup(props.client);
const { login, failure } = setup;
onMounted(setup.refresh);
</script>

<template>
  <p>{{ text.githubAbout }}</p>
  <p role="status">
    <template v-if="login === undefined">{{ text.githubChecking }}</template>
    <template v-else-if="login">{{ text.githubLinked(login) }}</template>
    <template v-else-if="!failure">{{ text.githubFirst }}</template>
  </p>
  <GithubApp :client="client" heading="h2" :setup="setup" />
  <p v-if="login"><a class="btn primary" :href="href('new-project')">{{ text.newProject }}</a></p>
</template>
