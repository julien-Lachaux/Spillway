<script setup lang="ts">
import { computed, nextTick, ref, shallowRef, useId, useTemplateRef, watch } from "vue";

import type { DataClient } from "../data/client";
import type { AgentSettings, ProjectAgents, PullRequest, Rule } from "../data/types";
import { CommandFailure, explain, type Explained } from "../failure";
import { useLoad } from "../load";
import type { Project } from "../model";
import { href } from "../route";
import { agentModeText, agentName, agentReason, agentsText, agentText, text } from "../strings";
import AddressLink from "./AddressLink.vue";
import AgentOverlay from "./AgentOverlay.vue";
import AgentPicker from "./AgentPicker.vue";
import BaseBanner from "./BaseBanner.vue";
import BaseButton from "./BaseButton.vue";
import DataTable from "./DataTable.vue";
import FailureNote from "./FailureNote.vue";
import StatePill from "./StatePill.vue";

const props = defineProps<{
  client: DataClient;
  /** `owner/repo` on GitHub; `null`: the project has none. */
  repository: string | null;
  project: Project;
  /** Of the definition of the project. `undefined`: being read; `null`: could not be. */
  read: ProjectAgents | null | undefined;
  /** An environment that answers has a clone. */
  reachable: boolean;
  rules: Rule[];
  /** `agent-<key>`: the one a link asked for. */
  part: string | null;
}>();

const rulesOf = (agent: string) =>
  props.rules.filter((r) => r.action.kind === "agent" && r.action.agent === agent);

const id = useId();
/** What GitHub has: every change starts from it. */
const settings = shallowRef<AgentSettings | null>(null);
const unread = shallowRef<(Explained & { code: string | null }) | null>(null);
const reading = ref(false);
let latest = 0;
async function load(): Promise<void> {
  if (props.repository === null) return;
  const mine = ++latest;
  reading.value = true;
  try {
    const found = await props.client.agentSettings(props.repository);
    if (mine !== latest) return;
    settings.value = found;
    unread.value = null;
  } catch (error) {
    if (mine === latest) unread.value = { ...explain(error), code: error instanceof CommandFailure ? error.code : null };
  } finally {
    if (mine === latest) reading.value = false;
  }
}
// GitHub is asked on opening and when the operator refreshes, not at each reading of the app.
useLoad(load, { onlyWhenAsked: true });
const blocked = computed(() => {
  if (props.repository === null) return agentsText.noGithub;
  if (unread.value) return agentsText.unread;
  return settings.value ? null : agentsText.reading;
});
const held = computed(() => blocked.value ?? (settings.value?.pending ? agentsText.waiting : null));
const requests = computed(() => {
  if (!settings.value) return [];
  const { pending, pending_texts } = settings.value;
  return [
    ...(pending ? [{ request: pending, about: agentsText.pendingChoice }] : []),
    ...Object.entries(pending_texts).map(([key, request]) => ({ request, about: agentsText.pendingText(agentName(key)) })),
  ];
});
const customised = (key: string) => settings.value?.agents.find((a) => a.key === key)?.customised === true;

const picking = ref(false);
const editing = ref<string | null>(null);
/** Where the focus comes back to: the agent whose dialog was open, or the choice of them all. */
const last = ref<string | null>(null);
const chooser = useTemplateRef<InstanceType<typeof BaseButton>>("chooser");
function edit(key: string): void {
  if (blocked.value || settings.value?.pending_texts[key]) return;
  editing.value = last.value = key;
}
function focusLast(): void {
  document.getElementById(`customise-${last.value}`)?.focus();
}
function opened(request: PullRequest, key: string | null): void {
  if (!settings.value) return;
  // A reading under way does not know it.
  latest++;
  reading.value = false;
  settings.value =
    key === null
      ? { ...settings.value, pending: request }
      : { ...settings.value, pending_texts: { ...settings.value.pending_texts, [key]: request } };
}

// The app moves the focus to what is there when the screen opens: the table comes later.
watch(() => props.read, async (value, before) => {
  // Not when it is read again: the operator is elsewhere by then.
  if (!value || before || !props.part) return;
  await nextTick();
  document.getElementById(props.part)?.focus();
});
</script>

<template>
  <section aria-labelledby="project-agents">
    <div class="section-head">
      <h2 id="project-agents">{{ agentsText.title }}</h2>
      <BaseButton ref="chooser" aria-haspopup="dialog" :unavailable="!!held" :aria-describedby="held ? `${id}-held` : undefined" @click="picking = true">
        {{ agentsText.choose }}
      </BaseButton>
    </div>
    <p class="detail">{{ agentsText.lead }}</p>
    <p v-if="settings?.former" class="detail">{{ agentsText.former }}</p>
    <p v-if="held" :id="`${id}-held`" class="detail">{{ held }}</p>
    <p v-if="unread">
      <FailureNote :failure="unread" />
      {{ " " }}
      <a v-if="unread.code === 'github_not_linked'" class="inline" :href="href('link-github')">{{ agentModeText.link }}</a>
    </p>
    <BaseBanner v-for="{ request, about } in requests" :key="request.number" severity="info">
      <p>
        <strong>{{ agentsText.pending(request.number) }}</strong> {{ about }}<br />
        <AddressLink :url="request.url" no-copy />
      </p>
    </BaseBanner>
    <p v-if="requests.length || unread">
      <BaseButton look="ghost" :name="agentsText.againName" :unavailable="reading" @click="reading || load()">{{ agentModeText.again }}</BaseButton>
    </p>
    <p v-if="!reachable" class="reason">{{ agentsText.noClone }}</p>
    <p v-else-if="read === undefined" role="status">{{ text.loading }}</p>
    <p v-else-if="read === null" class="reason">{{ agentsText.failed }}</p>
    <template v-else>
      <p v-if="!read.defined">{{ agentsText.undefined }}</p>
      <DataTable class="agents" :caption="agentsText.caption(project.id)" :columns="agentsText.columns">
        <tr v-for="agent in read.agents" :key="agent.key" :class="{ asked: part === `agent-${agent.key}` }">
          <th :id="`agent-${agent.key}`" scope="row" tabindex="-1">
            {{ agentName(agent.key) }}
            <span class="detail mono">{{ agentsText.file(agent.key, settings?.former === true) }}</span>
          </th>
          <td>{{ agentText[agent.key]?.mission }}</td>
          <td>
            <StatePill :severity="agent.active ? 'ok' : 'warning'">{{ agent.active ? agentsText.active : agentsText.inactive }}</StatePill>
          </td>
          <td>{{ agentReason[agent.reason] ?? agent.reason }}</td>
          <td>
            <template v-if="rulesOf(agent.key).length">
              <a v-for="rule in rulesOf(agent.key)" :key="rule.name" class="inline rule-link" :href="href('rules', project.id)">{{ rule.title }}</a>
            </template>
            <template v-else>—</template>
          </td>
          <td>
            <span v-if="customised(agent.key)" class="chip">{{ agentsText.customised }}</span>
            <BaseButton
              :id="`customise-${agent.key}`"
              look="ghost"
              aria-haspopup="dialog"
              :name="agentsText.customiseName(agentName(agent.key))"
              :unavailable="!!blocked || !!settings?.pending_texts[agent.key]"
              :aria-describedby="blocked ? `${id}-held` : settings?.pending_texts[agent.key] ? `${id}-${agent.key}-waits` : undefined"
              @click="edit(agent.key)"
            >
              {{ agentsText.customise }}
            </BaseButton>
            <span v-if="settings?.pending_texts[agent.key]" :id="`${id}-${agent.key}-waits`" class="detail">{{ agentsText.pendingRow(settings.pending_texts[agent.key]!.number) }}</span>
          </td>
        </tr>
      </DataTable>
    </template>
    <AgentPicker
      v-if="picking && settings && repository"
      :client="client"
      :project="project.id"
      :repository="repository"
      :settings="settings"
      :rules="rules"
      @opened="opened($event, null)"
      @close="picking = false"
      @left="chooser?.focus()"
    />
    <AgentOverlay
      v-if="editing && repository"
      :key="editing"
      :client="client"
      :repository="repository"
      :agent="editing"
      :active="settings?.agents.find((a) => a.key === editing)?.active ?? true"
      @opened="opened($event, editing)"
      @close="editing = null"
      @left="focusLast"
    />
  </section>
</template>
