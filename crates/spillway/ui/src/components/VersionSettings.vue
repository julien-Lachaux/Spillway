<script setup lang="ts">
import { computed } from "vue";

import type { DataClient } from "../data/client";
import type { Configuration, EnvironmentSnapshot, Orchestrator } from "../data/types";
import { useLoad } from "../load";
import { environmentName } from "../model";
import { updateTargets, versionRows, type VersionRow } from "../versions";
import { autoUpdate, configurationText, settingsText, text, updateState } from "../strings";
import ActionButton from "./ActionButton.vue";
import BaseBanner from "./BaseBanner.vue";
import StatePill from "./StatePill.vue";

const props = defineProps<{
  client: DataClient;
  configuration: Configuration;
  environments: EnvironmentSnapshot[];
  /** `null`: they could not be read. */
  orchestrators?: Orchestrator[] | null;
}>();

/** Asked once, when the rubric opens. `failed` is apart from "nothing is published". */
const release = useLoad(async () => ({ latest: await props.client.latestRelease() }));
const latest = computed(() => release.value?.latest ?? null);

const rows = computed(() =>
  versionRows(props.configuration.version, latest.value, props.environments, props.orchestrators ?? []),
);
const behind = computed(() => rows.value.some((r) => r.state === "behindClient" || r.state === "behindLatest"));
const unknown = computed(() => rows.value.some((r) => r.state === "unknown" || r.state === "incompatible"));
const all = computed(() => updateTargets(latest.value, props.environments));

const updateOne = (environment: string, version: string) => () =>
  props.client.requestUpdate(environment, version).then(() => {});
/** One after the other; a refusal does not stop the next one. */
async function updateAll(): Promise<void> {
  const version = latest.value;
  if (!version) return;
  const failures: string[] = [];
  for (const name of all.value.targets) {
    try {
      await props.client.requestUpdate(name, version);
    } catch (error) {
      failures.push(`${name} : ${error instanceof Error ? error.message : String(error)}`);
    }
  }
  if (failures.length) throw new Error(configurationText.someFailed(failures));
}
const byName = (name: string) => props.environments.find((e) => e.name === name);
const done = (name: string, version: string) =>
  byName(name)?.info?.kind === "local"
    ? configurationText.updatedOn(name, version)
    : configurationText.requestedOn(name);
/** What the environment says of the last update asked for, while it is not simply done. */
function last(row: VersionRow): string | null {
  const update = row.environment === null ? null : byName(row.environment)?.info?.update;
  if (!update || update.state === "done") return null;
  const said = configurationText.lastRequest(update.version, updateState[update.state]);
  return update.message ? `${said} (${update.message})` : said;
}
function stateLabel(row: VersionRow): string {
  if (row.state === "behindClient") return configurationText.updateAvailableTo(props.configuration.version);
  if (row.state === "behindLatest") return configurationText.updateAvailable;
  return settingsText.programState[row.state];
}
</script>

<template>
  <BaseBanner severity="info" role="status">
    <p v-if="release === undefined">{{ configurationText.checking }}</p>
    <p v-else-if="release === null">{{ configurationText.checkFailed }}</p>
    <template v-else-if="latest && behind">
      <p><strong>{{ configurationText.available(latest) }}</strong></p>
      <p class="detail">{{ configurationText.availableDetail }}</p>
    </template>
    <p v-else-if="latest === null">{{ configurationText.nothingPublished }}</p>
    <template v-else>
      <p><strong v-if="!unknown">{{ configurationText.upToDate }}</strong></p>
      <p class="detail">{{ configurationText.noUpdate }} <template v-if="unknown">{{ configurationText.someUnknown }}</template></p>
    </template>
  </BaseBanner>
  <p v-if="latest && all.targets.length">
    <ActionButton
      :label="configurationText.updateAll(latest)"
      :done="configurationText.allDone(latest)"
      :action="updateAll"
      tone="primary"
      :confirm="{
        title: configurationText.updateAllTitle(latest),
        detail: configurationText.updateAllDetail,
        list: all.left.length
          ? { heading: configurationText.notUpdated, items: all.left }
          : { heading: configurationText.updated, items: all.targets },
        action: configurationText.confirmUpdate,
      }"
    />
  </p>

  <div class="scroll" role="region" tabindex="0" :aria-label="settingsText.programsTable">
    <table>
      <caption class="visually-hidden">{{ settingsText.programsTable }}</caption>
      <thead>
        <tr><th v-for="column in settingsText.programColumns" :key="column" scope="col">{{ column }}</th></tr>
      </thead>
      <tbody>
        <tr v-for="row in rows" :key="`${row.program}/${row.place}`">
          <th scope="row" class="mono">{{ row.program }}</th>
          <td>{{ row.place }}</td>
          <td class="mono">{{ row.installed ?? text.unknown }}</td>
          <td>
            <span v-if="row.state === 'unknown'" class="detail">{{ settingsText.programState.unknown }}</span>
            <StatePill v-else :status="row.state === 'current' ? 'ok' : 'incompatible'">{{ stateLabel(row) }}</StatePill>
            <span v-if="row.program === 'spillway-env' && last(row)" class="detail">{{ last(row) }}</span>
          </td>
          <td>
            <ActionButton
              v-if="row.updatable && row.environment !== null"
              :label="configurationText.updateTo(configuration.version)"
              :name="configurationText.updateToName(configuration.version, row.environment)"
              :done="done(row.environment, configuration.version)"
              :action="updateOne(row.environment, configuration.version)"
            />
          </td>
        </tr>
      </tbody>
    </table>
  </div>

  <h3>{{ settingsText.autoUpdateTitle }}</h3>
  <p class="detail">{{ configurationText.autoUpdateNote }}</p>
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
            <!-- A local environment has no automatic update, whatever its settings say. -->
            <template v-if="environment.info?.kind === 'local'">
              {{ autoUpdate.off }} <span class="detail">{{ configurationText.noLocalAutoUpdate }}</span>
            </template>
            <template v-else-if="environment.status === 'ok' && environment.info?.auto_update">
              {{ autoUpdate[environment.info.auto_update] }} <span class="detail">{{ configurationText.fixedByRoot }}</span>
            </template>
            <span v-else class="detail">{{ text.unknown }}</span>
          </td>
        </tr>
      </tbody>
    </table>
  </div>
</template>
