<script setup lang="ts">
import PageHeader from "../components/PageHeader.vue";
import RolePills from "../components/RolePills.vue";
import StatusBadge from "../components/StatusBadge.vue";
import type { EnvironmentSnapshot } from "../data/types";
import { environmentReason } from "../failure";
import { shortTime } from "../format";
import { environmentName, hasRole } from "../model";
import { href } from "../route";
import { overviewText, text } from "../strings";

defineProps<{ environments: EnvironmentSnapshot[] }>();

/** What is used of what may run at once: workspaces on a `dev` environment, runs on a runner. */
function limit(environment: EnvironmentSnapshot): string {
  const { info, workspaces } = environment;
  if (hasRole(environment, "dev")) {
    if (!workspaces) return text.unknown;
    const most = info?.limits.max_workspaces;
    return most === undefined ? `${workspaces.length}` : `${workspaces.length} / ${most}`;
  }
  if (!info) return text.unknown;
  return info.limits.max_runs ? text.runsAtOnce(info.limits.max_runs) : "—";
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
        <tr><th v-for="column in text.environmentColumns" :key="column" scope="col">{{ column }}</th></tr>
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
            <span v-if="(environment.status === 'error' || environment.status === 'unconfirmed')" class="detail">{{ environmentReason(environment.status) }}</span>
          </td>
          <td class="mono">{{ environment.version ?? "—" }}</td>
          <td>
            <span v-if="compatibility(environment) === 'ok'" class="badge" data-severity="ok">{{ text.compatible }}</span>
            <span v-else-if="compatibility(environment) === 'no'" class="badge" data-severity="warning">{{ text.incompatibleContract }}</span>
            <span v-else class="detail">{{ text.compatibilityUnknown }}</span>
          </td>
          <td class="mono">{{ limit(environment) }}</td>
        </tr>
      </tbody>
    </table>
  </div>
</template>
