<script setup lang="ts">
// The help beside the screen, which stays usable.
import { computed } from "vue";

import type { DataClient } from "../data/client";
import { documentationText } from "../strings";
import DocumentationPage from "./DocumentationPage.vue";
import { language, type Place } from "./pages";

const { prefix = "help" } = defineProps<{
  client: DataClient;
  place: Place;
  version: string | null;
  /** Whether the section can be reached: not during the first launch. */
  full: boolean;
  /** Of its title, before those of the headings. */
  prefix?: string;
}>();
const emit = defineEmits<{ go: [to: Place]; close: []; section: [] }>();
const said = computed(() => documentationText[language.value]);
</script>

<template>
  <aside id="help-panel" class="help-panel" :aria-label="said.help" :lang="language">
    <header>
      <strong>{{ said.help }}</strong>
      <button v-if="full" type="button" class="ghost" @click="emit('section')">{{ said.full }}</button>
      <button type="button" class="picture" :aria-label="said.close" @click="emit('close')">
        <svg class="icon" viewBox="0 0 24 24" aria-hidden="true" focusable="false"><path d="M6 6l12 12M18 6L6 18" /></svg>
      </button>
    </header>
    <div class="help-body">
      <DocumentationPage :prefix="prefix" :client="client" :place="place" :version="version" @go="(to) => emit('go', to)" />
    </div>
  </aside>
</template>
