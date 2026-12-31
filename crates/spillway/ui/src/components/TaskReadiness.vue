<script setup lang="ts">
// The steps before a task of a project can start, each with what does it. Nothing once they are done.
import { computed, useId } from "vue";

import type { DataClient } from "../data/client";
import type { Configuration, Orchestrator } from "../data/types";
import { useLoad } from "../load";
import type { Project } from "../model";
import { isMissing, readinessOf, testsHere, type ReadyStep } from "../readiness";
import { repositoriesOf } from "../repository";
import { href } from "../route";
import { ownOrchestratorText, readyText as words, trustText } from "../strings";
import { placesOf, refusedAt, type Mode } from "../trust";
import ActionButton from "./ActionButton.vue";
import BaseCard from "./BaseCard.vue";
import StateSign from "./StateSign.vue";
import TrustButton from "./TrustButton.vue";

const props = defineProps<{
  client: DataClient;
  project: Project;
  /** `null`: they could not be read. */
  orchestrators: Orchestrator[] | null;
  configuration: Configuration | null;
  mode: Mode;
  /** Shown on the page of the project, where the mode is changed. */
  here?: boolean;
  /** Nothing can start: the steps are shown even when what is missing is not known. */
  always?: boolean;
}>();

const id = useId();
const matrix = useLoad(async () => {
  const read = await props.client.modelMatrix();
  return read.levels.length && !read.problem ? read : null;
});
const ready = computed(() => readinessOf(props.project, { ...props, matrix: matrix.value }));
const running = computed(() => ready.value.steps.find((s) => s.id === "orchestrator")!.state === "done");
const refused = computed(() => refusedAt(placesOf(props.project), props.mode));
/** What the orchestrator is told: the repository, and where a clone of it answers. */
const given = computed(() => {
  const repository = repositoriesOf(props.project)[0];
  const clone = props.project.clones.find((c) => c.environment.status === "ok");
  return repository && clone ? { repository, environment: clone.environment.name } : null;
});

function about(step: ReadyStep, state: string): string {
  const { on, stopped } = ready.value;
  if (step === "orchestrator") return on === "local" ? words.orchestrator.local : words.orchestrator.remote(on);
  if (step === "assigned") return stopped ? words.assigned.stopped : words.assigned.about;
  if (step === "matrix") return on === "local" ? words.matrix.about : words.matrix.remote;
  if (step === "provider") return state === "unknown" ? words.provider.unknown : words.provider.about;
  if (step === "runner" && testsHere(placesOf(props.project))) return words.runner.here;
  return words[step].about;
}

async function assign(): Promise<void> {
  await props.client.assignProject(given.value!.environment, given.value!.repository);
}
</script>

<template>
  <BaseCard v-if="always || isMissing(ready)" class="readiness" :aria-labelledby="id">
    <h2 :id="id">{{ words.title }}</h2>
    <p>{{ words.lead(project.id) }}</p>
    <ol class="stepper" :aria-labelledby="id">
      <li v-for="({ id: step, state }, index) in ready.steps" :key="step" :data-state="state">
        <span class="number" aria-hidden="true">
          <StateSign v-if="state === 'note'" level="warning" />
          <template v-else>{{ state === "done" ? "✓" : index + 1 }}</template>
        </span>
        <span>
          <strong>{{ words[step].name }}</strong>
          <span class="detail">{{ about(step, state) }}</span>
          <span v-if="state === 'todo' || state === 'note'" class="step-action">
            <ActionButton
              v-if="step === 'orchestrator' && ready.on === 'local'"
              tone="primary"
              :label="ownOrchestratorText.start"
              :name="ownOrchestratorText.startName"
              :done="ownOrchestratorText.started"
              :action="() => client.startOrchestrator()"
            />
            <a v-else-if="step === 'orchestrator'" class="inline" :href="href('environments', ready.on)">{{ words.orchestrator.see }}</a>
            <a v-else-if="step === 'assigned' && ready.stopped" class="inline" :href="href('orchestrator', 'projects')">{{ words.assigned.see }}</a>
            <ActionButton
              v-else-if="step === 'assigned'"
              :tone="running ? 'primary' : undefined"
              :label="words.assigned.give"
              :name="words.assigned.giveName(project.id)"
              :done="words.assigned.given"
              :blocked="!given ? words.assigned.noRepository : running ? undefined : words.assigned.startFirst"
              :action="assign"
            />
            <a v-else-if="step === 'matrix'" class="inline" :href="href('docs', 'model-routing')">{{ words.matrix.see }}</a>
            <a v-else-if="step === 'provider'" class="inline" :href="href('configuration', 'providers')">{{ words.provider.see }}</a>
            <a v-else-if="step === 'runner'" class="inline" :href="href('runners')">{{ words.runner.see }}</a>
            <span v-else class="trust-actions">
              <TrustButton v-for="place in refused" :key="place.environment.name" :client="client" :place="place" :mode="mode" tone="ghost" />
              {{ " " }}<a v-if="!here" class="inline" :href="href('projects', project.id)" :aria-label="trustText.changeModeName(project.id)">{{ words.agents.seeMode }}</a>
            </span>
          </span>
        </span>
        <span class="state">{{ words.state[state] }}</span>
      </li>
    </ol>
  </BaseCard>
</template>
