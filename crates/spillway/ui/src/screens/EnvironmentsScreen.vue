<script setup lang="ts">
import ActionButton from "../components/ActionButton.vue";
import PageHeader from "../components/PageHeader.vue";
import RolePills from "../components/RolePills.vue";
import StatePill from "../components/StatePill.vue";
import StatusBadge from "../components/StatusBadge.vue";
import type { DataClient } from "../data/client";
import type { EnvironmentSnapshot } from "../data/types";
import { environmentReason } from "../failure";
import { shortTime } from "../format";
import { useLoad } from "../load";
import { environmentName, hasRole } from "../model";
import { href } from "../route";
import { detailText, envSettingsText, overviewText, text } from "../strings";

const props = defineProps<{ client: DataClient; environments: EnvironmentSnapshot[] }>();

/** Runs going on, by runner; `null` when the queue cannot be read now. */
const running = useLoad(async () => {
  const runners = props.environments.flatMap((e) => (e.name !== null && hasRole(e, "runner") ? [e.name] : []));
  const counts = await Promise.all(
    runners.map((name) =>
      props.client.listRuns(name).then(
        (r) => (r.observed_at === null ? r.items.filter((i) => i.state === "running").length : null),
        () => null,
      ),
    ),
  );
  return new Map(runners.map((name, i) => [name, counts[i] ?? null]));
});

/** What may run at once: workspaces on a `dev` environment, runs on a runner. */
function limit(environment: EnvironmentSnapshot): { most: string; ceiling: number | null } {
  const { info } = environment;
  if (!info) return { most: text.unknown, ceiling: null };
  if (hasRole(environment, "dev")) {
    return { most: `${info.limits.max_workspaces}`, ceiling: info.limits.ceiling };
  }
  if (!info.limits.max_runs) return { most: "—", ceiling: null };
  return { most: envSettingsText.runs(info.limits.max_runs), ceiling: info.limits.runs_ceiling };
}

/** How much of it is used. */
function usage(environment: EnvironmentSnapshot): string {
  const { info, workspaces, name } = environment;
  if (hasRole(environment, "dev")) {
    if (!workspaces) return text.unknown;
    const most = info?.limits.max_workspaces;
    return most === undefined ? `${workspaces.length}` : `${workspaces.length} / ${most}`;
  }
  if (!info) return text.unknown;
  if (!info.limits.max_runs) return "—";
  const count = running.value?.get(name ?? "") ?? null;
  return count === null ? text.unknown : envSettingsText.runsUsed(count, info.limits.max_runs);
}

const compatibility = (environment: EnvironmentSnapshot) =>
  environment.status === "ok" ? "ok" : environment.status === "incompatible" ? "no" : "unknown";
</script>

<template>
  <PageHeader>
    <template #actions><a class="btn primary" :href="href('add-environment')">{{ text.addEnvironment }}</a></template>
  </PageHeader>
  <div class="scroll" role="region" tabindex="0" :aria-label="text.sections.environments">
    <table>
      <caption class="visually-hidden">{{ text.sections.environments }}</caption>
      <thead>
        <tr>
          <th v-for="column in envSettingsText.columns" :key="column" scope="col">{{ column }}</th>
          <th scope="col"><span class="visually-hidden">{{ envSettingsText.actions }}</span></th>
        </tr>
      </thead>
      <tbody>
        <tr v-for="environment in environments" :key="environmentName(environment)" :class="{ 'is-stale': environment.status === 'stale' }">
          <th scope="row">
            <a v-if="environment.name !== null" :href="href('environments', environment.name)">{{ environment.name }}</a>
            <template v-else>{{ environment.address }}</template>
            <span class="detail">{{ environment.name === "local" ? text.local : environment.name && environment.address }}</span>
          </th>
          <td>
            <RolePills v-if="environment.info?.roles" :roles="environment.info.roles" />
            <template v-else>{{ text.unknown }}</template>
          </td>
          <td>{{ environment.name === "local" ? text.accessLocal : text.accessSsh }}</td>
          <td>
            <StatusBadge :status="environment.status" />
            <span v-if="environment.status === 'stale' && environment.last_contact" class="detail">
              <span class="stale-tag">{{ overviewText.staleAt(shortTime(environment.last_contact)) }}</span>
            </span>
            <!-- An unreachable or incompatible environment says why in a banner above. -->
            <span v-if="(environment.status === 'error' || environment.status === 'unconfirmed')" class="detail">{{ environmentReason(environment) }}</span>
          </td>
          <td class="mono">{{ environment.version ?? "—" }}</td>
          <td>
            <StatePill v-if="compatibility(environment) === 'ok'" severity="ok">{{ text.compatible }}</StatePill>
            <StatePill v-else-if="compatibility(environment) === 'no'" severity="warning">{{ text.incompatibleContract }}</StatePill>
            <span v-else class="detail">{{ text.compatibilityUnknown }}</span>
          </td>
          <td>
            <span class="mono">{{ limit(environment).most }}</span>
            <span v-if="limit(environment).ceiling !== null" class="detail">{{ detailText.ceiling(limit(environment).ceiling!) }}</span>
          </td>
          <td class="mono">{{ usage(environment) }}</td>
          <td>
            <span v-if="environment.name !== null" class="actions">
              <ActionButton
                :label="envSettingsText.check"
                :name="envSettingsText.checkOf(environment.name)"
                :done="text.checked"
                :action="() => client.checkEnvironment(environment.name!)"
              />
              <a class="btn" :href="href('environments', environment.name)" :aria-label="envSettingsText.detailOf(environment.name)">{{ envSettingsText.detail }}</a>
            </span>
          </td>
        </tr>
      </tbody>
    </table>
  </div>
</template>
