<script setup lang="ts">
import { computed, ref, useId } from "vue";

import SelectBox from "../components/SelectBox.vue";
import type { DataClient } from "../data/client";
import type { JournalEntry, TrackedTask } from "../data/types";
import { dateTime, shortTime } from "../format";
import { useLoad } from "../load";
import { journalLines, type Level } from "../model";
import { href } from "../route";
import { journalText, text } from "../strings";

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

/** A line of the journal as a sentence, naming the task by its title where it is known. */
function sentence({ entry, task }: (typeof lines.value)[number]): string {
  const name = taskOf(task)?.task.title ?? task ?? entry.id;
  switch (entry.event) {
    case "start":
      return journalText.start(name, entry.model, entry.level);
    case "finish":
      return journalText.finish(name, entry.outcome, entry.attempts);
    case "review":
      return journalText.review(name, entry.verdict, entry.reviewer);
    case "approve":
      return journalText.approve(name, entry.level, entry.by);
  }
}
const origin = (line: (typeof lines.value)[number]) =>
  [text.journalEvent[line.entry.event], line.environment, line.project, line.agent].filter(Boolean).join(" · ");
const glyphs: Record<Level, string> = { ok: "●", info: "·", warning: "▲", danger: "✕" };
</script>

<template>
  <p v-if="all === undefined" role="status">{{ text.loading }}</p>
  <p v-else-if="all === null" class="reason">{{ text.unknown }}</p>
  <template v-else>
    <p v-if="all.missing.length" class="reason">{{ text.missing(all.missing.join(", ")) }}</p>
    <div v-if="all.unreadable.length" class="banner" data-severity="warning">
      <p>
        <strong>{{ journalText.unreadableTitle }}</strong>
        {{ all.unreadable.map((u) => journalText.unreadable(u.environment, u.lines)).join(", ") }}.
        {{ journalText.unreadableWhy }}
      </p>
    </div>
    <p v-if="lines.length === 0" class="detail">
      {{ all.missing.length || all.unreadable.length ? journalText.nothingRead : text.noJournal }}
    </p>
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
      <ol v-else class="feed" :aria-label="text.sections.journal">
        <li v-for="(line, index) in shown" :key="index">
          <time :datetime="line.entry.at" :title="dateTime(line.entry.at)">{{ shortTime(line.entry.at) }}</time>
          <span class="glyph" :data-level="line.level" aria-hidden="true">{{ glyphs[line.level] }}</span>
          <div>
            <p>
              <span class="visually-hidden">{{ text.journalLevels[line.level] }} : </span>{{ sentence(line) }}
            </p>
            <p class="detail">{{ origin(line) }}</p>
          </div>
          <a v-if="taskOf(line.task)" class="btn ghost" :href="href('tasks', `${taskOf(line.task)!.orchestrator}/${line.task}`)" :aria-label="text.openTask(taskOf(line.task)!.task.title)">{{ text.open }}</a>
          <a v-else class="btn ghost" :href="href('environments', line.environment)" :aria-label="journalText.openEnvironment(line.environment)">{{ text.open }}</a>
        </li>
      </ol>
    </template>
  </template>
</template>
