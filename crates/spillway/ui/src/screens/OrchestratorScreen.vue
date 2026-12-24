<script setup lang="ts">
import { computed } from "vue";

import MoveProject from "../components/MoveProject.vue";
import type { DataClient } from "../data/client";
import type { EnvironmentSnapshot, Orchestrator } from "../data/types";
import { dateTime } from "../format";
import { href } from "../route";
import { text } from "../strings";

const props = defineProps<{
  client: DataClient;
  environments: EnvironmentSnapshot[];
  /** `null`: they could not be read. */
  orchestrators: Orchestrator[] | null;
}>();

/** Running orchestrators of environments that answer: a move needs both ends. */
const able = computed(() =>
  (props.orchestrators ?? [])
    .filter(
      (o) =>
        o.state === "running" &&
        props.environments.some((e) => e.name === o.environment && e.status === "ok"),
    )
    .map((o) => o.environment),
);
const targets = (from: string) =>
  able.value.includes(from) ? able.value.filter((name) => name !== from) : [];
</script>

<template>
  <p v-if="orchestrators === null" class="reason">{{ text.unknown }}</p>
  <p v-else-if="orchestrators.length === 0" class="detail">{{ text.noOrchestrator }}</p>
  <div v-else class="scroll" role="region" tabindex="0" :aria-label="text.sections.orchestrator">
    <table>
      <caption class="visually-hidden">{{ text.sections.orchestrator }}</caption>
      <thead>
        <tr><th v-for="column in text.orchestratorColumns" :key="column" scope="col">{{ column }}</th></tr>
      </thead>
      <tbody>
        <tr v-for="one in orchestrators" :key="one.environment">
          <th scope="row"><a :href="href('environments', one.environment)">{{ one.environment }}</a></th>
          <td>{{ text.orchestratorState[one.state] }}</td>
          <td>{{ one.since ? dateTime(one.since) : "—" }}</td>
          <td class="mono">{{ one.version ?? text.unknown }}</td>
          <td>
            <div v-for="project in one.projects" :key="project">
              <a :href="href('projects', project)">{{ project }}</a>
              <MoveProject
                v-if="targets(one.environment).length"
                :client="client"
                :project="project"
                :from="one.environment"
                :targets="targets(one.environment)"
              />
            </div>
            <span v-if="one.projects.length === 0" class="detail">{{ text.noResult }}</span>
          </td>
        </tr>
      </tbody>
    </table>
  </div>
</template>
