<script setup lang="ts">
// The help beside the screen, which stays usable.
import { computed } from "vue";

import type { DataClient } from "../data/client";
import { documentationText } from "../strings";
import DocumentationPage from "./DocumentationPage.vue";
import { language, type Place } from "./pages";

defineProps<{
  client: DataClient;
  place: Place;
  version: string | null;
  /** Whether the section can be reached: not during the first launch. */
  full: boolean;
}>();
const emit = defineEmits<{ go: [to: Place]; close: []; section: [] }>();
const said = computed(() => documentationText[language.value]);
</script>

<template>
  <aside id="help-panel" class="help-panel" :aria-label="said.help" :lang="language">
    <header>
      <strong>{{ said.help }}</strong>
      <button v-if="full" type="button" class="ghost" @click="emit('section')">{{ said.full }}</button>
      <button type="button" class="ghost" :aria-label="said.close" @click="emit('close')"><span aria-hidden="true">✕</span></button>
    </header>
    <div class="help-body">
      <DocumentationPage prefix="help" :client="client" :place="place" :version="version" @go="(to) => emit('go', to)" />
    </div>
  </aside>
</template>
