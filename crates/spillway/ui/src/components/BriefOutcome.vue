<script setup lang="ts">
// What a definition leads to: the agents Spillway deduces, the commands it declares, and what is
// left to decide.
import { computed } from "vue";

import type { BriefReading } from "../data/types";
import { commandText } from "../model";
import { agentName, agentReason, agentsText, agentText, briefText as say, commandName } from "../strings";
import BaseBanner from "./BaseBanner.vue";
import StatePill from "./StatePill.vue";

const props = defineProps<{ reading: BriefReading }>();
const agents = computed(() => [...props.reading.agents].sort((a, b) => Number(b.active) - Number(a.active)));
</script>

<template>
  <p class="say">{{ say.agentsLead(agents.filter((a) => a.active).length, agents.length) }}</p>
  <div class="scroll" role="region" tabindex="0" :aria-label="say.steps.agents">
    <table>
      <caption class="visually-hidden">{{ say.steps.agents }}</caption>
      <thead>
        <tr><th v-for="column in say.agentColumns" :key="column" scope="col">{{ column }}</th></tr>
      </thead>
      <tbody>
        <tr v-for="agent in agents" :key="agent.key">
          <th scope="row">
            {{ agentName(agent.key) }}
            <span class="detail">{{ agentText[agent.key]?.mission }}</span>
          </th>
          <td>
            <StatePill :severity="agent.active ? 'ok' : 'warning'">{{ agent.active ? agentsText.active : agentsText.inactive }}</StatePill>
          </td>
          <td>{{ agentReason[agent.reason] ?? agent.reason }}</td>
        </tr>
      </tbody>
    </table>
  </div>
  <section v-if="reading.commands.length" class="brief-commands">
    <h2>{{ say.commands }}</h2>
    <p class="detail">{{ say.commandsDetail }}</p>
    <dl>
      <template v-for="command in reading.commands" :key="command.key">
        <dt>{{ commandName(command.key) }}</dt>
        <dd class="mono">{{ commandText(command.words) }}</dd>
      </template>
    </dl>
  </section>
  <BaseBanner v-if="reading.left" severity="warning">
    <p><strong>{{ say.left(reading.left) }}.</strong> {{ reading.creation ? say.leftDetail : say.leftDetailExisting }}</p>
  </BaseBanner>
  <p class="detail">{{ reading.creation ? say.nothingYet : say.byPullRequest }}</p>
</template>
