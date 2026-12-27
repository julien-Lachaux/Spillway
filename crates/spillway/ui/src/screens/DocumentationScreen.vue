<script setup lang="ts">
// The documentation: its pages at the left, with a search, and the one read beside them.
import { computed, ref } from "vue";

import type { DataClient } from "../data/client";
import DocumentationPage from "../documentation/DocumentationPage.vue";
import { language, search, type Place } from "../documentation/pages";
import { href } from "../route";
import { documentationText } from "../strings";
import FormField from "../components/FormField.vue";
import TextInput from "../components/TextInput.vue";

defineProps<{ client: DataClient; place: Place; version: string | null }>();
const emit = defineEmits<{ go: [to: Place] }>();

const said = computed(() => documentationText[language.value]);
const query = ref("");
const found = computed(() => search(language.value, query.value));
const count = computed(() => found.value.reduce((sum, part) => sum + part.pages.length, 0));
</script>

<template>
  <div class="docs">
    <nav class="doc-nav" :aria-label="said.pages" :lang="language">
      <FormField id="doc-search" :label="said.search" label-hidden v-slot="field">
        <TextInput v-bind="field" v-model="query" autocomplete="off" :placeholder="said.search" />
      </FormField>
      <p role="status" :class="count ? 'visually-hidden' : 'detail'">{{ query.trim() ? said.found(count) : "" }}</p>
      <template v-for="part in found" :key="part.title">
        <h2>{{ part.title }}</h2>
        <ul>
          <li v-for="page in part.pages" :key="page.name">
            <a :href="href('docs', page.name)" :aria-current="page.name === place.page ? 'page' : undefined">
              <span>{{ page.title }}</span>
              <small v-if="page.blocks === null">{{ said.online }}</small>
            </a>
          </li>
        </ul>
      </template>
    </nav>
    <DocumentationPage prefix="doc" :client="client" :place="place" :version="version" @go="(to) => emit('go', to)" />
  </div>
</template>
