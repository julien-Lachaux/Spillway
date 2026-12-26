<script setup lang="ts">
import { computed, nextTick, watch } from "vue";

import type { DataClient } from "../data/client";
import type { Rule } from "../data/types";
import { useLoad } from "../load";
import type { Project } from "../model";
import { href } from "../route";
import { agentName, agentReason, agentsText, agentText, text } from "../strings";

const props = defineProps<{
  client: DataClient;
  project: Project;
  rules: Rule[];
  /** `agent-<key>`: the one a link asked for. */
  part: string | null;
}>();

// Every clone has the same base branch: the first that answers is asked.
const clone = computed(() => props.project.clones.find((c) => c.environment.status === "ok") ?? null);
const from = computed(() => clone.value && `${clone.value.environment.name}\n${clone.value.repository.project}`);
const read = useLoad(async () => {
  if (from.value === null) return null;
  const [environment, repository] = from.value.split("\n");
  return props.client.projectAgents(environment!, repository!);
});
const rulesOf = (agent: string) =>
  props.rules.filter((r) => r.action.kind === "agent" && r.action.agent === agent);

// The app moves the focus to what is there when the screen opens: the table comes later.
watch(read, async (value, before) => {
  // Not when it is read again: the operator is elsewhere by then.
  if (!value || before || !props.part) return;
  await nextTick();
  document.getElementById(props.part)?.focus();
});
</script>

<template>
  <section aria-labelledby="project-agents">
    <h2 id="project-agents">{{ agentsText.title }}</h2>
    <p class="detail">{{ agentsText.lead }}</p>
    <p v-if="clone === null" class="reason">{{ agentsText.noClone }}</p>
    <p v-else-if="read === undefined" role="status">{{ text.loading }}</p>
    <p v-else-if="read === null" class="reason">{{ agentsText.failed }}</p>
    <template v-else>
      <p v-if="!read.defined">{{ agentsText.undefined }}</p>
      <div class="scroll" role="region" tabindex="0" :aria-label="agentsText.caption(project.id)">
        <table class="agents">
          <caption class="visually-hidden">{{ agentsText.caption(project.id) }}</caption>
          <thead>
            <tr><th v-for="column in agentsText.columns" :key="column" scope="col">{{ column }}</th></tr>
          </thead>
          <tbody>
            <tr v-for="agent in read.agents" :key="agent.key" :class="{ asked: part === `agent-${agent.key}` }">
              <th :id="`agent-${agent.key}`" scope="row" tabindex="-1">
                {{ agentName(agent.key) }}
                <span class="detail mono">{{ agentsText.file(agent.key) }}</span>
              </th>
              <td>{{ agentText[agent.key]?.mission }}</td>
              <td>
                <span class="badge" :data-severity="agent.active ? 'ok' : 'warning'">{{ agent.active ? agentsText.active : agentsText.inactive }}</span>
              </td>
              <td>{{ agentReason[agent.reason] ?? agent.reason }}</td>
              <td>
                <template v-if="rulesOf(agent.key).length">
                  <a v-for="rule in rulesOf(agent.key)" :key="rule.name" class="inline rule-link" :href="href('rules', project.id)">{{ rule.title }}</a>
                </template>
                <template v-else>—</template>
              </td>
            </tr>
          </tbody>
        </table>
      </div>
    </template>
  </section>
</template>
