<script setup lang="ts">
import { computed, ref, useId } from "vue";

import type { DataClient } from "../data/client";
import type { JournalEntry } from "../data/types";
import { dateTime } from "../format";
import { useLoad } from "../load";
import { href } from "../route";
import { text } from "../strings";

const props = defineProps<{ client: DataClient }>();

const all = useLoad(() => props.client.journal());
const environment = ref("");
const environmentId = useId();
const environments = computed(() => [...new Set(all.value?.items.map((l) => l.environment) ?? [])]);
const shown = computed(
  () => all.value?.items.filter((l) => environment.value === "" || l.environment === environment.value) ?? [],
);

function detail(entry: JournalEntry): string {
  switch (entry.event) {
    case "start":
      return text.journalStart(entry.task, entry.model, entry.level);
    case "finish":
      return text.journalFinish(entry.id, entry.outcome, entry.attempts);
    case "review":
      return text.journalReview(entry.id, entry.verdict, entry.reviewer);
    case "approve":
      return text.journalApprove(entry.task, entry.level, entry.by);
  }
}
</script>

<template>
  <p v-if="all === undefined" role="status">{{ text.loading }}</p>
  <p v-else-if="all === null" class="reason">{{ text.unknown }}</p>
  <template v-else>
    <p v-if="all.missing.length" class="reason">{{ text.missing(all.missing.join(", ")) }}</p>
    <div class="filters">
      <p>
        <label :for="environmentId">{{ text.filterEnvironment }}</label>
        <select :id="environmentId" v-model="environment">
          <option value="">{{ text.allEnvironments }}</option>
          <option v-for="name in environments" :key="name" :value="name">{{ name }}</option>
        </select>
      </p>
    </div>
    <p v-if="shown.length === 0" class="detail">{{ text.noJournal }}</p>
    <div v-else class="scroll" role="region" tabindex="0" :aria-label="text.sections.journal">
      <table>
        <caption class="visually-hidden">{{ text.sections.journal }}</caption>
        <thead>
          <tr><th v-for="column in text.journalColumns" :key="column" scope="col">{{ column }}</th></tr>
        </thead>
        <tbody>
          <tr v-for="(line, index) in shown" :key="index">
            <th scope="row"><time :datetime="line.entry.at">{{ dateTime(line.entry.at) }}</time></th>
            <td><a :href="href('environments', line.environment)">{{ line.environment }}</a></td>
            <td>{{ text.journalEvent[line.entry.event] }}</td>
            <td>{{ detail(line.entry) }}</td>
          </tr>
        </tbody>
      </table>
    </div>
  </template>
</template>
