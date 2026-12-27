<script setup lang="ts">
import { onMounted, ref, useId } from "vue";

import BaseButton from "./BaseButton.vue";
import FailureNote from "./FailureNote.vue";
import { explain, type Explained } from "../failure";
import type { DataClient } from "../data/client";
import type { GithubRepositories } from "../data/types";
import { text } from "../strings";

const props = defineProps<{ client: DataClient }>();
/** `owner/repo`. */
const chosen = defineModel<string>({ required: true });

const page = ref(1);
const list = ref<GithubRepositories | null>(null);
const busy = ref(false);
const failure = ref<Explained | null>(null);
const id = useId();

async function read(wanted: number): Promise<void> {
  if (busy.value) return;
  busy.value = true;
  failure.value = null;
  try {
    list.value = await props.client.githubRepositories(wanted);
    page.value = wanted;
  } catch (error) {
    failure.value = explain(error);
  } finally {
    busy.value = false;
  }
}

const adopted = (value: boolean | null) =>
  value === null ? text.spillwayUnknown : value ? text.yes : text.no;

onMounted(() => read(1));
</script>

<template>
  <div class="picker">
    <p role="status" class="detail">{{ busy ? text.repositoriesLoading : "" }}</p>
    <template v-if="failure">
      <p><FailureNote :failure="failure" /></p>
      <p><BaseButton @click="read(page)">{{ text.retry }}</BaseButton></p>
    </template>
    <template v-if="list">
      <p v-if="!list.installed" class="reason">{{ text.appNotInstalled }}</p>
      <p v-else-if="list.repositories.length === 0" class="detail">{{ text.noGithubRepository }}</p>
      <div v-else class="scroll" role="region" tabindex="0" :aria-label="text.repositories">
        <table>
          <caption class="visually-hidden">{{ text.repositories }}</caption>
          <thead>
            <tr><th v-for="column in text.repositoryChoiceColumns" :key="column" scope="col">{{ column }}</th></tr>
          </thead>
          <tbody>
            <tr v-for="one in list.repositories" :key="one.repository">
              <td>
                <input
                  v-model="chosen"
                  type="radio"
                  :name="`${id}-repository`"
                  :value="one.repository"
                  :aria-label="text.chooseRepository(one.repository)"
                />
              </td>
              <th scope="row"><code>{{ one.repository }}</code></th>
              <td>{{ one.private ? text.privateShort : text.publicRepository }}</td>
              <td>{{ adopted(one.spillway) }}</td>
            </tr>
          </tbody>
        </table>
      </div>
      <p v-if="page > 1 || list.more">
        <BaseButton :unavailable="busy || page === 1" @click="page > 1 && read(page - 1)">
          {{ text.previousPage }}
        </BaseButton>
        <BaseButton :unavailable="busy || !list.more" @click="list.more && read(page + 1)">
          {{ text.nextPage }}
        </BaseButton>
      </p>
    </template>
  </div>
</template>
