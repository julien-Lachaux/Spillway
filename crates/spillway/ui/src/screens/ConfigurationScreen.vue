<script setup lang="ts">
import { computed, ref } from "vue";

import ApprovalSettings from "../components/ApprovalSettings.vue";
import FontLicences from "../components/FontLicences.vue";
import GithubSettings from "../components/GithubSettings.vue";
import KeyEditor from "../components/KeyEditor.vue";
import LimitSettings from "../components/LimitSettings.vue";
import NotificationSettings from "../components/NotificationSettings.vue";
import ThresholdSettings from "../components/ThresholdSettings.vue";
import type { DataClient } from "../data/client";
import type {
  Configuration,
  EnvironmentSnapshot,
  EnvironmentStatus,
  Orchestrator,
  Settings,
} from "../data/types";
import { environmentName } from "../model";
import { href } from "../route";
import { autoUpdate, settingsText, text } from "../strings";

const props = defineProps<{
  client: DataClient;
  configuration: Configuration;
  environments: EnvironmentSnapshot[];
  /** `null`: they could not be read. */
  orchestrators?: Orchestrator[] | null;
  /** Tasks at work, and what needs attention. */
  running: number;
  waiting: number;
  save: (change: Partial<Settings>) => Promise<void>;
  test: () => Promise<void>;
  /** The rubric shown. */
  item: string | null;
}>();

const failed = ref(false);

async function toggle(event: Event): Promise<void> {
  const box = event.target as HTMLInputElement;
  failed.value = false;
  try {
    await props.save({ shortcuts_enabled: box.checked });
  } catch {
    failed.value = true;
    box.checked = props.configuration.shortcuts_enabled;
  }
}

const items = ["github", "providers", "approvals", "versions", "limits", "alerts", "notifications", "shortcuts"] as const;
const shown = computed(() => items.find((i) => i === props.item) ?? "github");

const testing = ref(false);
const testSaid = ref("");

async function testProviders(): Promise<void> {
  if (testing.value) return;
  testing.value = true;
  testSaid.value = "";
  try {
    await props.test();
    testSaid.value = text.providersTested;
  } catch (error) {
    testSaid.value = text.actionFailed(error instanceof Error ? error.message : String(error));
  } finally {
    testing.value = false;
  }
}

/** The programs that report a version, and how each stands next to the client's. */
const programs = computed(() => {
  const client = props.configuration.version;
  const stateOf = (status: EnvironmentStatus | undefined, version: string | null) =>
    status === "incompatible"
      ? ("incompatible" as const)
      : status !== "ok" || version === null
        ? ("unknown" as const)
        : version === client
          ? ("current" as const)
          : ("different" as const);
  return [
    { program: text.clientName, place: text.workstation, installed: client, state: "current" as const },
    ...props.environments.map((e) => ({
      program: "spillway-env",
      place: environmentName(e),
      installed: e.version,
      state: stateOf(e.status, e.version),
    })),
    ...(props.orchestrators ?? [])
      .filter((o) => o.version !== null)
      .map((o) => ({
        program: "spillway-orchestrator",
        place: o.environment === "local" ? text.workstation : o.environment,
        installed: o.version,
        state: stateOf(props.environments.find((e) => e.name === o.environment)?.status, o.version),
      })),
  ];
});
</script>

<template>
  <div class="split">
    <nav class="sub-nav" :aria-label="text.rubricsLabel">
      <ul>
        <li v-for="name in items" :key="name">
          <a :href="href('configuration', name)" :aria-current="shown === name ? 'page' : undefined">{{ text.rubrics[name] }}</a>
        </li>
      </ul>
    </nav>
    <div class="pane">
      <section v-if="shown === 'github'" aria-labelledby="configuration-github">
        <h2 id="configuration-github" tabindex="-1">GitHub</h2>
        <GithubSettings :client="client" />
      </section>

      <section v-if="shown === 'providers'" aria-labelledby="configuration-providers">
        <h2 id="configuration-providers" tabindex="-1">{{ text.providersTitle }}</h2>
        <p v-if="configuration.providers.length === 0" class="detail">{{ text.noProvider }}</p>
        <template v-else>
          <div class="scroll" role="region" tabindex="0" :aria-label="text.providersTable">
            <table>
              <caption class="visually-hidden">{{ text.providersTable }}</caption>
              <thead>
                <tr><th v-for="column in text.providerColumns" :key="column" scope="col">{{ column }}</th></tr>
              </thead>
              <tbody>
                <tr v-for="one in configuration.providers" :key="`${one.provider}/${one.environment}`">
                  <th scope="row">{{ one.provider }}</th>
                  <td>{{ one.environment }}</td>
                  <td>{{ one.configured ? text.yes : text.no }}</td>
                  <td>
                    <span v-if="one.responds === null" class="detail">{{ text.notTested }}</span>
                    <span v-else class="badge" :data-status="one.responds ? 'ok' : 'error'">{{ one.responds ? text.yes : text.no }}</span>
                  </td>
                </tr>
              </tbody>
            </table>
          </div>
          <p><button type="button" :aria-disabled="testing" @click="testProviders">{{ text.testProviders }}</button></p>
          <p role="status" class="detail">{{ testSaid }}</p>
        </template>
        <p class="detail">{{ settingsText.subscriptions }}</p>
      </section>

      <section v-if="shown === 'approvals'" aria-labelledby="configuration-approvals">
        <h2 id="configuration-approvals" tabindex="-1">{{ text.rubrics.approvals }}</h2>
        <ApprovalSettings :ssh-agent="configuration.ssh_agent" :save="save" />
      </section>

      <section v-if="shown === 'versions'" aria-labelledby="configuration-versions">
        <h2 id="configuration-versions" tabindex="-1">{{ text.versionsTitle }}</h2>
        <div class="scroll" role="region" tabindex="0" :aria-label="settingsText.programsTable">
          <table>
            <caption class="visually-hidden">{{ settingsText.programsTable }}</caption>
            <thead>
              <tr><th v-for="column in settingsText.programColumns" :key="column" scope="col">{{ column }}</th></tr>
            </thead>
            <tbody>
              <tr v-for="row in programs" :key="`${row.program}/${row.place}`">
                <th scope="row" class="mono">{{ row.program }}</th>
                <td>{{ row.place }}</td>
                <td class="mono">{{ row.installed ?? text.unknown }}</td>
                <td>
                  <span v-if="row.state === 'unknown'" class="detail">{{ settingsText.programState.unknown }}</span>
                  <span v-else class="badge" :data-status="row.state === 'current' ? 'ok' : 'incompatible'">{{ settingsText.programState[row.state] }}</span>
                </td>
              </tr>
            </tbody>
          </table>
        </div>
        <h3>{{ settingsText.autoUpdateTitle }}</h3>
        <p class="detail">{{ settingsText.autoUpdateNote }}</p>
        <div class="scroll" role="region" tabindex="0" :aria-label="settingsText.autoUpdateTable">
          <table>
            <caption class="visually-hidden">{{ settingsText.autoUpdateTable }}</caption>
            <thead>
              <tr><th v-for="column in settingsText.autoUpdateColumns" :key="column" scope="col">{{ column }}</th></tr>
            </thead>
            <tbody>
              <tr v-for="environment in environments" :key="environmentName(environment)">
                <th scope="row">{{ environmentName(environment) }}</th>
                <td>
                  <template v-if="environment.status === 'ok' && environment.info?.auto_update">{{ autoUpdate[environment.info.auto_update] }}</template>
                  <span v-else class="detail">{{ text.unknown }}</span>
                </td>
              </tr>
            </tbody>
          </table>
        </div>
        <FontLicences />
      </section>

      <section v-if="shown === 'limits'" aria-labelledby="configuration-limits">
        <h2 id="configuration-limits" tabindex="-1">{{ text.rubrics.limits }}</h2>
        <LimitSettings :client="client" :environments="environments" />
      </section>

      <section v-if="shown === 'alerts'" aria-labelledby="configuration-alerts">
        <h2 id="configuration-alerts" tabindex="-1">{{ text.thresholdsTitle }}</h2>
        <ThresholdSettings :configuration="configuration" :environments="environments" :save="save" />
      </section>

      <section v-if="shown === 'notifications'" aria-labelledby="configuration-notifications">
        <h2 id="configuration-notifications" tabindex="-1">{{ text.rubrics.notifications }}</h2>
        <NotificationSettings
          :client="client"
          :configuration="configuration"
          :running="running"
          :waiting="waiting"
          :save="save"
        />
      </section>

      <section v-if="shown === 'shortcuts'" aria-labelledby="configuration-shortcuts">
        <h2 id="configuration-shortcuts" tabindex="-1">{{ text.shortcutsTitle }}</h2>
        <p>
          <label>
            <input type="checkbox" :checked="configuration.shortcuts_enabled" @change="toggle" />
            {{ text.shortcutsEnabled }}
          </label>
        </p>
        <p v-if="failed" role="alert">{{ text.saveFailed }}</p>
        <KeyEditor :chosen="configuration.shortcuts" :save="(shortcuts) => save({ shortcuts })" />
      </section>
    </div>
  </div>
</template>

<style scoped>
.split {
  display: flex;
  flex-wrap: wrap;
  align-items: flex-start;
  gap: 22px;
}

.sub-nav {
  width: 190px;
}

.sub-nav ul {
  margin: 0;
  padding: 0;
  list-style: none;
}

.pane {
  flex: 1;
  min-width: min(100%, 30rem);
}

.pane > section {
  margin-top: 0;
}

h3 {
  margin-top: 22px;
}

/* Little room: the rubrics go above the pane, which gets the whole width. */
@container content (max-width: 820px) {
  .split {
    flex-direction: column;
    flex-wrap: nowrap;
    align-items: stretch;
  }

  .sub-nav {
    width: auto;
  }

  .sub-nav ul {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }

  .pane {
    flex: none;
    min-width: 0;
  }
}
</style>
