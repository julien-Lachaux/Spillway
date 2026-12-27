<script setup lang="ts">
// The creations set aside while their project was being described: nothing exists on GitHub yet.
import { onMounted, ref } from "vue";

import type { DataClient } from "../data/client";
import type { PausedBrief } from "../data/types";
import { explain } from "../failure";
import { href } from "../route";
import { briefText as say } from "../strings";
import ActionButton from "./ActionButton.vue";
import BaseBanner from "./BaseBanner.vue";

const props = defineProps<{ client: DataClient }>();
const paused = ref<PausedBrief[]>([]);
const failure = ref("");

async function read(): Promise<void> {
  try {
    paused.value = await props.client.briefs();
    failure.value = "";
  } catch (error) {
    failure.value = explain(error).text;
  }
}
async function drop(repository: string): Promise<void> {
  await props.client.dropBrief(repository);
  await read();
}
onMounted(read);
</script>

<template>
  <p v-if="failure" role="alert" class="reason">{{ failure }}</p>
  <BaseBanner v-for="one in paused" :key="one.repository" split severity="info">
    <p>
      <strong>{{ say.paused(one.repository) }}</strong>
      {{ say.pausedDetail(one.step) }}
    </p>
    <div class="actions">
      <a class="btn primary" :href="href('brief', one.repository)" :aria-label="say.resumeName(one.repository)">{{ say.resume }}</a>
      <ActionButton
        :label="say.drop"
        tone="danger"
        :name="say.dropName(one.repository)"
        :done="say.dropped"
        :confirm="{ title: say.dropTitle(one.repository), detail: say.dropDetail }"
        :action="() => drop(one.repository)"
      />
    </div>
  </BaseBanner>
</template>
