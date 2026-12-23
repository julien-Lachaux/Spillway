<script setup lang="ts">
import { onMounted, ref, shallowRef } from "vue";

import EnvironmentSection from "./components/EnvironmentSection.vue";
import type { DataClient } from "./data/client";
import type { EnvironmentSnapshot } from "./data/types";
import { text } from "./strings";

const props = defineProps<{ client: DataClient }>();

const environments = shallowRef<EnvironmentSnapshot[] | null>(null);
const failed = ref(false);

async function load(): Promise<void> {
  failed.value = false;
  try {
    environments.value = await props.client.listEnvironments();
  } catch {
    failed.value = true;
  }
}

onMounted(load);
</script>

<template>
  <a class="skip" href="#content">{{ text.skip }}</a>
  <main id="content" tabindex="-1">
    <h1>{{ text.title }}</h1>
    <div v-if="failed" role="alert">
      <p>{{ text.loadFailed }}</p>
      <button type="button" @click="load">{{ text.retry }}</button>
    </div>
    <p v-else-if="environments === null" role="status">{{ text.loading }}</p>
    <p v-else-if="environments.length === 0">{{ text.none }}</p>
    <template v-else>
      <EnvironmentSection
        v-for="environment in environments"
        :key="environment.name ?? environment.address ?? ''"
        :environment="environment"
      />
    </template>
  </main>
</template>
