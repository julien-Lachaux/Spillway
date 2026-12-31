<script setup lang="ts">
import { computed, ref } from "vue";

import ApprovalSettings from "../components/ApprovalSettings.vue";
import CheckBox from "../components/CheckBox.vue";
import DisplaySettings from "../components/DisplaySettings.vue";
import FontLicences from "../components/FontLicences.vue";
import GithubSettings from "../components/GithubSettings.vue";
import KeyEditor from "../components/KeyEditor.vue";
import LimitSettings from "../components/LimitSettings.vue";
import OrchestratorDefaults from "../components/OrchestratorDefaults.vue";
import ProviderSettings from "../components/ProviderSettings.vue";
import NotificationSettings from "../components/NotificationSettings.vue";
import ThresholdSettings from "../components/ThresholdSettings.vue";
import VersionSettings from "../components/VersionSettings.vue";
import type { DataClient } from "../data/client";
import type {
  Configuration,
  EnvironmentSnapshot,
  Orchestrator,
  Settings,
} from "../data/types";
import { href } from "../route";
import { configurationText, text } from "../strings";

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
  test: (provider?: string) => Promise<Configuration>;
  /** The rubric shown. */
  item: string | null;
  /** What a rubric opens on. */
  part: string | null;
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

const items = ["github", "providers", "orchestrator", "approvals", "versions", "limits", "alerts", "notifications", "display", "shortcuts"] as const;
const shown = computed(() => items.find((i) => i === props.item) ?? "github");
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
        <ProviderSettings :client="client" :configuration="configuration" :environments="environments" :test="test" :part="part" />
      </section>

      <section v-if="shown === 'orchestrator'" aria-labelledby="configuration-orchestrator">
        <h2 id="configuration-orchestrator" tabindex="-1">{{ configurationText.defaultsTitle }}</h2>
        <OrchestratorDefaults :configuration="configuration" :environments="environments" :save="save" />
      </section>

      <section v-if="shown === 'approvals'" aria-labelledby="configuration-approvals">
        <h2 id="configuration-approvals" tabindex="-1">{{ text.rubrics.approvals }}</h2>
        <ApprovalSettings :ssh-agent="configuration.ssh_agent" :save="save" />
      </section>

      <section v-if="shown === 'versions'" aria-labelledby="configuration-versions">
        <h2 id="configuration-versions" tabindex="-1">{{ text.versionsTitle }}</h2>
        <VersionSettings :client="client" :configuration="configuration" :environments="environments" :orchestrators="orchestrators" />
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

      <section v-if="shown === 'display'" aria-labelledby="configuration-display">
        <h2 id="configuration-display" tabindex="-1">{{ text.rubrics.display }}</h2>
        <DisplaySettings />
      </section>

      <section v-if="shown === 'shortcuts'" aria-labelledby="configuration-shortcuts">
        <h2 id="configuration-shortcuts" tabindex="-1">{{ text.shortcutsTitle }}</h2>
        <p>
          <CheckBox :model-value="configuration.shortcuts_enabled" @change="toggle">{{ text.shortcutsEnabled }}</CheckBox>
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

/* A heading after a table, in this screen and in the rubrics' own components. */
.pane :deep(h3) {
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
