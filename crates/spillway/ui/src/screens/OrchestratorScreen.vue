<script setup lang="ts">
import type { DataClient } from "../data/client";
import { dateTime } from "../format";
import { useLoad } from "../load";
import { href } from "../route";
import { text } from "../strings";

const props = defineProps<{ client: DataClient }>();

const all = useLoad(() => props.client.orchestrators());
</script>

<template>
  <p v-if="all === undefined" role="status">{{ text.loading }}</p>
  <p v-else-if="all === null" class="reason">{{ text.unknown }}</p>
  <p v-else-if="all.length === 0" class="detail">{{ text.noOrchestrator }}</p>
  <div v-else class="scroll" role="region" tabindex="0" :aria-label="text.sections.orchestrator">
    <table>
      <caption class="visually-hidden">{{ text.sections.orchestrator }}</caption>
      <thead>
        <tr><th v-for="column in text.orchestratorColumns" :key="column" scope="col">{{ column }}</th></tr>
      </thead>
      <tbody>
        <tr v-for="one in all" :key="one.environment">
          <th scope="row"><a :href="href('environments', one.environment)">{{ one.environment }}</a></th>
          <td>{{ text.orchestratorState[one.state] }}</td>
          <td>{{ one.since ? dateTime(one.since) : "—" }}</td>
          <td class="mono">{{ one.version ?? text.unknown }}</td>
          <td>
            <a v-for="project in one.projects" :key="project" class="clone" :href="href('projects', project)">{{ project }}</a>
            <span v-if="one.projects.length === 0" class="detail">{{ text.noResult }}</span>
          </td>
        </tr>
      </tbody>
    </table>
  </div>
</template>
