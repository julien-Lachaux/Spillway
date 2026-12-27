<script setup lang="ts">
// The way into the guided setup of GitHub: the first launch, the configuration and the link screen
// share it.
import { computed, nextTick, ref, useId, useTemplateRef } from "vue";

import type { DataClient } from "../data/client";
import { setupSteps, type GithubSetupState } from "../github-setup";
import { githubSetupText as words } from "../strings";
import BaseButton from "./BaseButton.vue";
import FailureNote from "./FailureNote.vue";
import GithubSetup from "./GithubSetup.vue";

const props = defineProps<{ client: DataClient; heading: "h2" | "h3"; setup: GithubSetupState }>();
/** The four steps are checked. */
const emit = defineEmits<{ finish: [] }>();

const id = useId();
const { app, login, access, done, failure } = props.setup;
const known = computed(() => app.value !== undefined && login.value !== undefined);
const complete = computed(() => done.value.length === setupSteps.length);
/** `over`: from the first step, with another app. */
const open = ref<"on" | "over" | null>(null);
const opener = useTemplateRef("opener");

async function close(finished: boolean): Promise<void> {
  open.value = null;
  await props.setup.refresh();
  if (finished) emit("finish");
  await nextTick();
  opener.value?.focus();
}
</script>

<template>
  <section v-if="known" :aria-labelledby="`${id}-title`">
    <component :is="heading" :id="`${id}-title`">{{
      complete ? words.yours : done.length ? words.started : words.fourSteps
    }}</component>
    <template v-if="complete">
      <dl class="pairs">
        <dt>{{ words.clientId }}</dt>
        <dd class="mono">{{ app?.client_id }}</dd>
      </dl>
      <p v-if="app?.from_variable" class="detail">{{ words.fromVariable }}</p>
      <p v-else><BaseButton ref="opener" @click="open = 'over'">{{ words.change }}</BaseButton></p>
    </template>
    <template v-else>
      <p class="detail">{{ done.length ? words.resume(done.length) : words.why }}</p>
      <p v-if="failure"><FailureNote :failure="failure" /></p>
      <p><BaseButton ref="opener" look="primary" @click="open = 'on'">{{ done.length ? words.takeUp : words.name }}</BaseButton></p>
    </template>
    <GithubSetup
      v-if="open"
      :client="client"
      :app="app ?? null"
      :login="login ?? null"
      :access="access"
      :done="open === 'over' ? [] : done"
      @quit="close(false)"
      @finish="close(true)"
    />
  </section>
</template>
