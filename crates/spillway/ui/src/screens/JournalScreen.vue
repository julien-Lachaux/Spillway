<script setup lang="ts">
import { computed, ref } from "vue";

import BaseBanner from "../components/BaseBanner.vue";
import BaseButton from "../components/BaseButton.vue";
import EmptyState from "../components/EmptyState.vue";
import FormField from "../components/FormField.vue";
import SelectBox from "../components/SelectBox.vue";
import type { DataClient } from "../data/client";
import type { EnvironmentSnapshot, ProjectRules, TrackedTask } from "../data/types";
import { dateTime, shortTime } from "../format";
import { useLoad } from "../load";
import { groupedName, journalLines, levelGlyph, rulesOf, type Level } from "../model";
import { categoryName, tellFact, tellPass, type Category, type Told } from "../news";
import { href } from "../route";
import { emptyText, journalText, text } from "../strings";

const props = defineProps<{
  client: DataClient;
  environments: EnvironmentSnapshot[];
  rules: ProjectRules[];
  tasks: TrackedTask[];
}>();

const all = useLoad(() => props.client.journal());
const lines = computed(() => {
  const items = all.value?.items ?? [];
  const attempts = new Map(journalLines(items).map((line) => [line.entry, line]));
  return items.map((line) => {
    const told =
      "entry" in line
        ? tellAttempt(attempts.get(line.entry)!)
        : "event" in line
          ? tellFact(line.event, line.environment, (slug) => holds(line.environment, slug))
          : tellPass(line.pass, titleOf(line.pass));
    // One project, one name: the filter would list it twice.
    const project = told.project && groupedName(told.project, line.environment, props.environments);
    return { at: line.at, environment: line.environment, ...told, project };
  });
});
const holds = (environment: string, slug: string) =>
  props.environments.some((e) => e.name === environment && e.workspaces?.some((w) => w.slug === slug));
const titleOf = ({ project, rule }: { project: string; rule: string }) =>
  rulesOf(props.rules, project)?.rules.find((r) => r.name === rule)?.title ?? null;
const filters = ref({ environment: "", project: "", agent: "", event: "", level: "" });
const first = ref<{ focus(): void }[]>([]);

const distinct = (values: (string | null)[]) =>
  [...new Set(values.filter((v): v is string => v !== null))].sort();
const choices = computed(() => [
  { key: "environment" as const, label: text.filterEnvironment, all: text.allEnvironments, options: distinct(lines.value.map((l) => l.environment)).map((v) => [v, v]) },
  { key: "project" as const, label: text.filterProject, all: text.allProjects, options: distinct(lines.value.map((l) => l.project)).map((v) => [v, v]) },
  { key: "agent" as const, label: text.agent, all: text.allAgents, options: distinct(lines.value.map((l) => l.by)).map((v) => [v, v]) },
  { key: "event" as const, label: text.eventType, all: text.allTypes, options: distinct(lines.value.map((l) => l.category)).map((v) => [v, categoryName[v as Category]]) },
  { key: "level" as const, label: text.severityFilter, all: text.allSeverities, options: (Object.keys(text.journalLevels) as Level[]).map((v) => [v, text.journalLevels[v]]) },
]);
const shown = computed(() =>
  lines.value.filter(
    (l) =>
      (filters.value.environment === "" || l.environment === filters.value.environment) &&
      (filters.value.project === "" || l.project === filters.value.project) &&
      (filters.value.agent === "" || l.by === filters.value.agent) &&
      (filters.value.event === "" || l.category === filters.value.event) &&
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

type Attempt = ReturnType<typeof journalLines>[number];
/** An attempt as a sentence, naming the task by its title where it is known. */
function sentence({ entry, task }: Attempt): string {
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
function tellAttempt(line: Attempt): Told {
  const task = taskOf(line.task);
  return {
    category: line.entry.event,
    level: line.level,
    text: sentence(line),
    project: line.project,
    by: line.agent,
    link: task
      ? { label: text.openTask(task.task.title), href: href("tasks", `${task.orchestrator}/${line.task}`) }
      : { label: journalText.openEnvironment(line.environment), href: href("environments", line.environment) },
  };
}
const origin = (line: (typeof lines.value)[number]) =>
  [categoryName[line.category], line.environment, line.project, line.by].filter(Boolean).join(" · ");
</script>

<template>
  <p v-if="all === undefined" role="status">{{ text.loading }}</p>
  <p v-else-if="all === null" class="reason">{{ text.unknown }}</p>
  <template v-else>
    <p v-if="all.missing.length" class="reason">{{ text.missing(all.missing.join(", ")) }}</p>
    <BaseBanner v-if="all.unreadable.length" severity="warning">
      <p>
        <strong>{{ journalText.unreadableTitle }}</strong>
        {{ all.unreadable.map((u) => journalText.unreadable(u.environment, u.lines)).join(", ") }}.
        {{ journalText.unreadableWhy }}
      </p>
    </BaseBanner>
    <p v-if="lines.length === 0 && (all.missing.length || all.unreadable.length)" class="detail">{{ journalText.nothingRead }}</p>
    <EmptyState v-else-if="lines.length === 0" :title="emptyText.journal.title">
      {{ emptyText.journal.why }}
    </EmptyState>
    <template v-else>
      <div class="filters">
        <p v-for="choice in choices" :key="choice.key">
          <FormField :label="choice.label" v-slot="field">
            <SelectBox
              v-bind="field"
              ref="first"
              v-model="filters[choice.key]"
              :options="[{ value: '', label: choice.all }, ...choice.options.map((o) => ({ value: o[0]!, label: o[1]! }))]"
            />
          </FormField>
        </p>
        <p role="status" class="detail">{{ text.eventCount(shown.length) }}</p>
      </div>
      <EmptyState v-if="shown.length === 0" :title="text.noResultFound">
        {{ text.noEventMatches }}
        <template #actions>
          <BaseButton @click="clear">{{ text.clearFilters }}</BaseButton>
        </template>
      </EmptyState>
      <ol v-else class="feed" :aria-label="text.sections.journal">
        <li v-for="(line, index) in shown" :key="index">
          <time :datetime="line.at" :title="dateTime(line.at)">{{ shortTime(line.at) }}</time>
          <span class="glyph" :data-level="line.level" aria-hidden="true">{{ levelGlyph[line.level] }}</span>
          <div>
            <p>
              <span class="visually-hidden">{{ text.journalLevels[line.level] }} : </span>{{ line.text }}
            </p>
            <p class="detail">{{ origin(line) }}</p>
          </div>
          <a v-if="line.link" class="btn ghost" :href="line.link.href" :aria-label="line.link.label">{{ text.open }}</a>
        </li>
      </ol>
    </template>
  </template>
</template>
