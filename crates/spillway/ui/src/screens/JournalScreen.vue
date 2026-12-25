<script setup lang="ts">
import { computed, ref, useId } from "vue";

import SelectBox from "../components/SelectBox.vue";
import type { DataClient } from "../data/client";
import type { JournalEntry, TrackedTask } from "../data/types";
import { dateTime } from "../format";
import { useLoad } from "../load";
import { journalLines, type Level } from "../model";
import { href } from "../route";
import { text } from "../strings";

const props = defineProps<{ client: DataClient; tasks: TrackedTask[] }>();

const all = useLoad(() => props.client.journal());
const lines = computed(() => journalLines(all.value?.items ?? []));
const filters = ref({ environment: "", project: "", agent: "", event: "", level: "" });
const id = useId();
const first = ref<{ focus(): void }[]>([]);

const distinct = (values: (string | null)[]) =>
  [...new Set(values.filter((v): v is string => v !== null))].sort();
const choices = computed(() => [
  { key: "environment" as const, label: text.filterEnvironment, all: text.allEnvironments, options: distinct(lines.value.map((l) => l.environment)).map((v) => [v, v]) },
  { key: "project" as const, label: text.filterProject, all: text.allProjects, options: distinct(lines.value.map((l) => l.project)).map((v) => [v, v]) },
  { key: "agent" as const, label: text.agent, all: text.allAgents, options: distinct(lines.value.map((l) => l.agent)).map((v) => [v, v]) },
  { key: "event" as const, label: text.eventType, all: text.allTypes, options: distinct(lines.value.map((l) => l.entry.event)).map((v) => [v, text.journalEvent[v as JournalEntry["event"]]]) },
  { key: "level" as const, label: text.severityFilter, all: text.allSeverities, options: (Object.keys(text.journalLevels) as Level[]).map((v) => [v, text.journalLevels[v]]) },
]);
const shown = computed(() =>
  lines.value.filter(
    (l) =>
      (filters.value.environment === "" || l.environment === filters.value.environment) &&
      (filters.value.project === "" || l.project === filters.value.project) &&
      (filters.value.agent === "" || l.agent === filters.value.agent) &&
      (filters.value.event === "" || l.entry.event === filters.value.event) &&
      (filters.value.level === "" || l.level === filters.value.level),
  ),
);
/** The one task of this id: two orchestrators may use the same. */
function taskOf(task: string | null) {
  const found = props.tasks.filter((t) => t.task.id === task);
  return found.length === 1 ? found[0]! : null;
}
function clear(): void {
  filters.value = { environment: "", project: "", agent: "", event: "", level: "" };
  // The button leaves with the empty result.
  first.value[0]?.focus();
}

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
    <p v-if="lines.length === 0" class="detail">{{ text.noJournal }}</p>
    <template v-else>
      <div class="filters">
        <p v-for="choice in choices" :key="choice.key">
          <label :for="`${id}-${choice.key}`">{{ choice.label }}</label>
          <SelectBox
            :id="`${id}-${choice.key}`"
            ref="first"
            v-model="filters[choice.key]"
            :options="[{ value: '', label: choice.all }, ...choice.options.map((o) => ({ value: o[0]!, label: o[1]! }))]"
          />
        </p>
        <p role="status" class="detail">{{ text.eventCount(shown.length) }}</p>
      </div>
      <template v-if="shown.length === 0">
        <p><strong>{{ text.noResultFound }}</strong></p>
        <p class="detail">{{ text.noEventMatches }}</p>
        <p><button type="button" @click="clear">{{ text.clearFilters }}</button></p>
      </template>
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
              <td>{{ text.journalLevels[line.level] }}</td>
              <td>{{ detail(line.entry) }}</td>
              <td>
                <a v-if="taskOf(line.task)" :href="href('tasks', `${taskOf(line.task)!.orchestrator}/${line.task}`)" :aria-label="text.openTask(taskOf(line.task)!.task.title)">{{ text.open }}</a>
              </td>
            </tr>
          </tbody>
        </table>
      </div>
    </template>
  </template>
</template>
