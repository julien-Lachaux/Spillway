<script setup lang="ts">
// One page of the documentation, in the section or in the help panel.
import { computed, onMounted, onUnmounted, ref, watch } from "vue";

import type { DataClient } from "../data/client";
import { href } from "../route";
import { documentationText } from "../strings";
import DocumentationText from "./DocumentationText";
import { choose, language, languages, pageOf, translate, type Place } from "./pages";
import BaseBanner from "../components/BaseBanner.vue";
import BaseButton from "../components/BaseButton.vue";

const props = defineProps<{
  client: DataClient;
  place: Place;
  version: string | null;
  /** Comes before the identifiers: `<prefix>` is the title. */
  prefix: string;
}>();
const emit = defineEmits<{ go: [to: Place] }>();

const page = computed(() => pageOf(language.value, props.place.page));
const said = computed(() => documentationText[language.value]);
const address = (to: Place) =>
  to.part === null ? href("docs", to.page) : href("docs", to.page, encodeURIComponent(to.part));

const online = ref(navigator.onLine);
const look = () => (online.value = navigator.onLine);
onMounted(() => {
  window.addEventListener("online", look);
  window.addEventListener("offline", look);
});
onUnmounted(() => {
  window.removeEventListener("online", look);
  window.removeEventListener("offline", look);
});

const failure = ref<string | null>(null);
watch(
  () => props.place,
  () => (failure.value = null),
);
async function open(): Promise<void> {
  failure.value = null;
  try {
    const { page: name, part } = translate(props.place, language.value);
    await props.client.openDocumentation(language.value, name, part);
  } catch (error) {
    failure.value = error instanceof Error ? error.message : String(error);
  }
}
</script>

<template>
  <article v-if="page" class="doc" :lang="language" :aria-labelledby="prefix">
    <h2 :id="prefix" class="doc-title" tabindex="-1">{{ page.title }}</h2>
    <div class="doc-meta">
      <div class="segments joined" role="group" :aria-label="said.language">
        <BaseButton v-for="one in languages" :key="one" :lang="one" :aria-pressed="language === one" @click="choose(one)">{{ documentationText[one].name }}</BaseButton>
      </div>
      <span v-if="page.blocks">{{ said.offline }}<template v-if="version"> · {{ said.version(version) }}</template></span>
      <BaseButton v-if="page.blocks && online" look="ghost" @click="open">{{ said.open }} <span aria-hidden="true">↗</span></BaseButton>
    </div>
    <DocumentationText v-if="page.blocks" :blocks="page.blocks" :page="page.name" :prefix="prefix" :under="2" :address="address" :table="said.table" @go="(to) => emit('go', to)" />
    <template v-else>
      <p>{{ said.isOnline }}</p>
      <BaseBanner v-if="!online" as="p" severity="warning">{{ said.noNetwork }}</BaseBanner>
      <p v-else><BaseButton look="primary" @click="open">{{ said.open }} <span aria-hidden="true">↗</span></BaseButton></p>
    </template>
    <p v-if="failure" role="alert" class="reason">{{ said.openFailed(failure) }}</p>
  </article>
</template>
