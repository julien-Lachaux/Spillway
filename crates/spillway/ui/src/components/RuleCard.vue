<script setup lang="ts">
import { computed, ref, shallowRef, useId, watch } from "vue";

import type { DataClient } from "../data/client";
import type { Rule, RulePass, TrackedTask } from "../data/types";
import { dateTime, duration, shortTime } from "../format";
import { agentHref, commandText, isEnabled } from "../model";
import { href } from "../route";
import { agentName, ruleEvent, rulesText, ruleTrigger, text } from "../strings";
import BaseCard from "./BaseCard.vue";
import PassResult from "./PassResult.vue";
import RuleSwitch from "./RuleSwitch.vue";
import StateSign from "./StateSign.vue";

const props = defineProps<{
  client: DataClient;
  /** The project as the interface names it, with its group. */
  project: string;
  orchestrator: string;
  rule: Rule;
  tasks: TrackedTask[];
  blocked: string | null;
  /** The orchestrator stops with the workstation. */
  onWorkstation: boolean;
}>();

const id = useId();
const open = ref(false);
/** `undefined`: not read yet; `null`: could not be. */
const runs = shallowRef<RulePass[] | null | undefined>(undefined);
const missable = computed(
  () => props.onWorkstation && props.rule.trigger.event === "schedule" && isEnabled(props.rule) && props.rule.trigger.at,
);

/** Read when it is opened, and again when the last pass is another one or has ended. */
watch(
  [open, () => `${props.rule.last_pass?.id}/${props.rule.last_pass?.state}`],
  async (_, __, onCleanup) => {
    if (!open.value) return;
    let stale = false;
    onCleanup(() => (stale = true));
    const read = await props.client
      .ruleRuns(props.orchestrator, props.rule.project, props.rule.name)
      .catch(() => null);
    if (!stale) runs.value = read;
  },
);
const taskOf = (pass: RulePass) =>
  pass.task !== null &&
  props.tasks.some((t) => t.orchestrator === props.orchestrator && t.task.id === pass.task);
</script>

<template>
  <BaseCard class="rule" :aria-labelledby="id">
    <h2 :id="id">{{ rule.title }}</h2>
    <p v-if="rule.action.kind === 'agent' && rule.agent_active === false" class="notice">
      <StateSign level="warning" />{{ " " }}{{ rulesText.inactiveLead }}
      <a class="inline" :href="agentHref(project, rule.action.agent)">{{ agentName(rule.action.agent) }}</a>
      {{ rulesText.inactive }}
    </p>
    <p v-if="missable" class="notice"><StateSign level="warning" />{{ " " }}{{ rulesText.missed(missable) }}</p>
    <h3>{{ rulesText.definition }} <span class="tag">{{ rulesText.readOnly }}</span></h3>
    <dl>
      <dt>{{ rulesText.when }}</dt>
      <dd>{{ ruleTrigger(rule.trigger) }}</dd>
      <dt>{{ rulesText.does }}</dt>
      <dd v-if="rule.action.kind === 'agent'">
        {{ rulesText.agent }}
        <a class="inline" :href="agentHref(project, rule.action.agent)">{{ agentName(rule.action.agent) }}</a>,
        {{ rulesText.level(rule.action.level) }}
      </dd>
      <dd v-else>{{ rulesText.run }} <code>{{ commandText(rule.action.argv) }}</code></dd>
      <template v-if="rule.action.kind === 'agent'">
        <dt>{{ rulesText.instructions }}</dt>
        <dd class="instructions">{{ rule.action.instructions }}</dd>
      </template>
      <dt>{{ rulesText.definedIn }}</dt>
      <dd><code>{{ rulesText.file }}</code></dd>
      <dt>{{ rulesText.runsOn }}</dt>
      <dd>
        {{ rulesText[rule.role] }}
        <span class="detail">{{ rule.role === "dev" ? rulesText.devWhy : rulesText.runnerWhy }}</span>
      </dd>
      <template v-if="rule.next_at && isEnabled(rule)">
        <dt>{{ rulesText.next }}</dt>
        <dd>{{ dateTime(rule.next_at) }}</dd>
      </template>
    </dl>
    <h3>{{ rulesText.activation }}</h3>
    <p v-if="rule.environments.length === 0" class="detail">{{ rulesText.noPlace[rule.role] }}</p>
    <div v-else class="rule-places">
      <RuleSwitch
        v-for="place in rule.environments"
        :key="place.name"
        :client="client"
        :orchestrator="orchestrator"
        :rule="rule"
        :place="place"
        :blocked="blocked"
      />
    </div>
    <p>
      {{ rulesText.last }} :
      <template v-if="rule.last_pass">
        {{ rulesText.lastOn(shortTime(rule.last_pass.at), rule.last_pass.environment) }}
        <PassResult :pass="rule.last_pass" />
      </template>
      <span v-else class="detail">{{ rulesText.never }}</span>
    </p>
    <details v-if="rule.last_pass" @toggle="open = ($event.target as HTMLDetailsElement).open">
      <summary>{{ rulesText.history }} ({{ rule.pass_count }})<span class="visually-hidden"> : {{ rule.title }}</span></summary>
      <p v-if="open && runs === undefined" role="status">{{ text.loading }}</p>
      <p v-else-if="runs === null" class="reason">{{ rulesText.historyFailed }}</p>
      <div v-else-if="runs" class="scroll" role="region" tabindex="0" :aria-label="rulesText.historyOf(rule.title)">
        <table>
          <caption class="visually-hidden">{{ rulesText.historyOf(rule.title) }}</caption>
          <thead>
            <tr><th v-for="column in rulesText.historyColumns" :key="column" scope="col">{{ column }}</th></tr>
          </thead>
          <tbody>
            <tr v-for="pass in runs" :key="pass.id">
              <th scope="row"><time :datetime="pass.at" :title="dateTime(pass.at)">{{ shortTime(pass.at) }}</time></th>
              <td>{{ pass.environment }}</td>
              <td>{{ ruleEvent(pass.event) }}</td>
              <td><PassResult :pass="pass" /></td>
              <td>{{ pass.duration_seconds === null ? "—" : duration(pass.duration_seconds) }}</td>
              <td>
                {{ pass.note }}
                <a v-if="taskOf(pass)" class="inline" :href="href('tasks', `${orchestrator}/${pass.task}`)" :aria-label="rulesText.openTaskOf(dateTime(pass.at))">{{ rulesText.openTask }}</a>
              </td>
            </tr>
          </tbody>
        </table>
      </div>
    </details>
  </BaseCard>
</template>
