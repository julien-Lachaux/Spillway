<script setup lang="ts">
import { computed } from "vue";

import BaseBanner from "../components/BaseBanner.vue";
import EmptyState from "../components/EmptyState.vue";
import FormField from "../components/FormField.vue";
import RuleCard from "../components/RuleCard.vue";
import SelectBox from "../components/SelectBox.vue";
import type { DataClient } from "../data/client";
import type { Collected, Orchestrator, ProjectRules, TrackedTask } from "../data/types";
import { dateTime } from "../format";
import { isEnabled, projectNamed, rulesOf, shortName, type Project } from "../model";
import { href, replace } from "../route";
import { emptyText, rulesText } from "../strings";

const props = defineProps<{
  client: DataClient;
  projects: Project[];
  /** `null`: they could not be read. */
  rules: Collected<ProjectRules> | null;
  orchestrators: Orchestrator[] | null;
  tasks: TrackedTask[];
  /** The project asked for, else the first. */
  item: string | null;
}>();

/** With the projects an orchestrator manages and no known environment has cloned. */
const names = computed(() => {
  const known = props.projects.map((p) => p.id);
  const others = (props.rules?.items ?? [])
    .map((r) => r.project)
    .filter((name) => !known.some((k) => shortName(k) === name));
  return [...known, ...others];
});
const project = computed({
  get: () => projectNamed(names.value.map((name) => ({ id: name })), props.item ?? "")?.id ?? names.value[0] ?? "",
  set: (name) => replace(href("rules", name)),
});
const found = computed(() => rulesOf(props.rules?.items ?? [], project.value));
const orchestrator = computed(() => props.orchestrators?.find((o) => o.environment === found.value?.orchestrator));
const stopped = computed(() => found.value !== null && orchestrator.value?.state !== "running");
/** The process runs, but the project was stopped alone: its rules can still be turned on or off. */
const stoppedAlone = computed(() => orchestrator.value?.stopped.includes(found.value?.project ?? "") ?? false);
const onWorkstation = computed(() => found.value?.orchestrator === "local");
const active = computed(() => found.value?.rules.some(isEnabled) ?? false);
</script>

<template>
  <EmptyState v-if="names.length === 0" :title="emptyText.rules.title">
    {{ emptyText.rules.why }}
    <template #actions>
      <a class="btn" :href="href('projects')">{{ rulesText.toProjects }}</a>
    </template>
  </EmptyState>
  <template v-else>
    <div class="filters">
      <p>
        <FormField :label="rulesText.project" v-slot="field">
          <SelectBox v-bind="field" v-model="project" :options="names.map((n) => ({ value: n, label: n }))" />
        </FormField>
      </p>
    </div>
    <BaseBanner severity="info">
      <p><strong>{{ rulesText.readOnlyTitle }}</strong> {{ rulesText.readOnlyDetail }}</p>
    </BaseBanner>
    <template v-if="found === null">
      <BaseBanner v-if="rules === null || rules.missing.length" severity="warning">
        <p><strong>{{ rulesText.unknownTitle }}</strong> {{ rulesText.unknownDetail(rules?.missing.join(", ") || "—") }}</p>
      </BaseBanner>
      <BaseBanner v-else split severity="info">
        <p><strong>{{ rulesText.unmanagedTitle }}</strong> {{ rulesText.unmanagedDetail }}</p>
        <a class="btn" :href="href('orchestrator', 'projects')">{{ rulesText.changeOrchestrator }}</a>
      </BaseBanner>
    </template>
    <template v-else>
      <BaseBanner v-if="active && (stopped || stoppedAlone)" split>
        <p><strong>{{ rulesText.stoppedTitle }}</strong> {{ rulesText.stoppedDetail(project) }}</p>
        <a class="btn" :href="href('orchestrator', 'projects')">{{ rulesText.startOrchestrator }}</a>
      </BaseBanner>
      <BaseBanner v-else-if="active && onWorkstation" split severity="warning">
        <p><strong>{{ rulesText.workstationTitle }}</strong> {{ rulesText.workstationDetail(project) }}</p>
        <a class="btn" :href="href('orchestrator', 'projects')">{{ rulesText.changeOrchestrator }}</a>
      </BaseBanner>
      <BaseBanner v-if="found.error" severity="warning">
        <p>
          <strong>{{ rulesText.errorTitle }}</strong>
          {{ rulesText.errorDetail(found.checked_at && dateTime(found.checked_at)) }}
        </p>
        <p class="detail">{{ found.error }}</p>
      </BaseBanner>
      <BaseBanner v-if="found.problems.length">
        <p><strong>{{ rulesText.problemsTitle }}</strong></p>
        <ul>
          <li v-for="problem in found.problems" :key="problem">{{ problem }}</li>
        </ul>
      </BaseBanner>
      <template v-if="found.rules.length === 0 && !found.problems.length && !found.error">
        <p v-if="found.checked_at === null" class="detail">{{ rulesText.notRead }}</p>
        <EmptyState v-else :title="rulesText.none(project)">
          {{ rulesText.noneDetail }}
        </EmptyState>
      </template>
      <RuleCard
        v-for="rule in found.rules"
        :key="`${project}/${rule.name}`"
        :client="client"
        :project="project"
        :orchestrator="found.orchestrator"
        :rule="rule"
        :tasks="tasks"
        :blocked="stopped ? rulesText.orchestratorDown : null"
        :on-workstation="onWorkstation"
      />
    </template>
  </template>
</template>
