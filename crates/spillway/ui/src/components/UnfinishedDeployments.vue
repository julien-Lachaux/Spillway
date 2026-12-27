<script setup lang="ts">
// The deployments that stopped on the way: each goes on from where it is.
import { onMounted, ref, useId } from "vue";

import type { DataClient } from "../data/client";
import type { Deployment } from "../data/types";
import { explain } from "../failure";
import { href } from "../route";
import { text } from "../strings";
import ActionButton from "./ActionButton.vue";
import BaseCard from "./BaseCard.vue";

const props = defineProps<{ client: DataClient }>();

const unfinished = ref<Deployment[]>([]);
const failure = ref("");
const id = useId();

async function read(): Promise<void> {
  try {
    unfinished.value = (await props.client.deployments()).filter((d) => d.next !== "done");
    failure.value = "";
  } catch (error) {
    failure.value = explain(error).text;
  }
}

async function abandon(one: Deployment): Promise<void> {
  await props.client.abandonDeployment(one.environment, one.repository);
  await read();
}

onMounted(read);
</script>

<template>
  <p v-if="failure" role="alert" class="reason">{{ failure }}</p>
  <BaseCard v-if="unfinished.length" class="unfinished" :aria-labelledby="id">
    <h2 :id="id">{{ text.unfinished }}</h2>
    <ul>
      <li v-for="one in unfinished" :key="`${one.repository}@${one.environment}`">
        <span><code>{{ one.repository }}</code> · {{ one.environment }} · {{ text.nextStep[one.next] }}</span>
        <span class="actions">
          <a
            class="btn"
            :href="href('deployment', `${one.environment}/${one.repository}`)"
            :aria-label="text.resume(one.repository, one.environment)"
            >{{ text.resumeShort }}</a
          >
          <ActionButton
            :label="text.abandon"
            tone="danger"
            :name="text.abandonOne(one.repository, one.environment)"
            :done="text.abandoned"
            :confirm="{ title: text.abandonTitle(one.repository, one.environment), detail: text.abandonDetail }"
            :action="() => abandon(one)"
          />
        </span>
      </li>
    </ul>
  </BaseCard>
</template>
