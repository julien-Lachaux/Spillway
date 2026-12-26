<script setup lang="ts">
import { computed, reactive, useId } from "vue";

import type { DataClient } from "../data/client";
import type { EnvironmentSnapshot } from "../data/types";
import { environmentReason } from "../failure";
import { useLoad } from "../load";
import { hasRole } from "../model";
import { href } from "../route";
import { text } from "../strings";
import ActionButton from "./ActionButton.vue";

/** Workspaces at once on the workstation, as the command line bounds them. */
const LOCAL_MAX = 16;

const props = defineProps<{ client: DataClient; environments: EnvironmentSnapshot[] }>();

type Named = EnvironmentSnapshot & { name: string };
const named = computed(() => props.environments.filter((e): e is Named => e.name !== null));
const developers = computed(() => named.value.filter((e) => hasRole(e, "dev")));
const runners = computed(() => named.value.filter((e) => hasRole(e, "runner")));

const id = useId();
/** What is typed, by environment and limit; what is not typed shows the limit in force. */
const typed = reactive<Record<string, number>>({});
const local = (environment: Named) => environment.info?.kind === "local";
const editable = (environment: Named) => environment.status === "ok" && environment.info !== null;

const running = useLoad(async () => {
  const answers = await Promise.all(
    runners.value.map((e) =>
      props.client.listRuns(e.name).then(
        (r) => (r.observed_at === null ? r.items.filter((i) => i.state === "running").length : null),
        () => null,
      ),
    ),
  );
  return new Map(runners.value.map((e, i) => [e.name, answers[i] ?? null]));
});

const request = (environment: string, key: "max_workspaces" | "max_runs", value: number) => () =>
  props.client.requestLimit(environment, key, value).then(() => {});
const done = (environment: Named) =>
  local(environment) ? text.limitSaved : text.limitRequested(environment.name);
</script>

<template>
  <h3>{{ text.workspaceLimits }}</h3>
  <p class="detail">{{ text.workspaceLimitsNote }}</p>
  <p v-if="developers.length === 0" class="detail">{{ text.noLimit }}</p>
  <div v-else class="scroll" role="region" tabindex="0" :aria-label="text.workspaceLimits">
    <table>
      <caption class="visually-hidden">{{ text.workspaceLimits }}</caption>
      <thead>
        <tr><th v-for="column in text.limitColumns" :key="column" scope="col">{{ column }}</th></tr>
      </thead>
      <tbody>
        <tr v-for="environment in developers" :key="environment.name">
          <th scope="row"><a :href="href('environments', environment.name)">{{ environment.name }}</a></th>
          <td>
            <template v-if="environment.info">
              <template v-if="editable(environment)">
                <label :for="`${id}-w-${environment.name}`" class="visually-hidden">{{ text.limitOf(environment.name) }}</label>
                <input
                  :id="`${id}-w-${environment.name}`"
                  type="number"
                  min="1"
                  :max="local(environment) ? LOCAL_MAX : (environment.info.limits.ceiling ?? undefined)"
                  :value="typed[`w/${environment.name}`] ?? environment.info.limits.max_workspaces"
                  @input="typed[`w/${environment.name}`] = Number(($event.target as HTMLInputElement).value)"
                />
                <ActionButton
                  :label="local(environment) ? text.saveLimit : text.requestLimit"
                  :name="local(environment) ? text.saveLimitName(environment.name) : text.requestLimitName(environment.name)"
                  :done="done(environment)"
                  :action="request(environment.name, 'max_workspaces', typed[`w/${environment.name}`] ?? environment.info.limits.max_workspaces)"
                />
              </template>
              <span v-else>{{ environment.info.limits.max_workspaces }} <span class="detail">{{ environmentReason(environment.status) }}</span></span>
              <span v-if="environment.info.limits.ceiling !== null" class="detail">{{ text.rootCeiling(environment.info.limits.ceiling) }}</span>
            </template>
            <span v-else class="detail">{{ text.unknown }}</span>
          </td>
          <td>
            {{ environment.workspaces && environment.info ? `${environment.workspaces.length} / ${environment.info.limits.max_workspaces}` : text.unknown }}
          </td>
          <td class="detail">{{ environment.info ? (local(environment) ? text.setByYou : text.setUnderCeiling) : text.unknown }}</td>
        </tr>
      </tbody>
    </table>
  </div>

  <template v-if="runners.length">
    <h3>{{ text.runLimits }}</h3>
    <p class="detail">{{ text.runLimitsNote }}</p>
    <div class="scroll" role="region" tabindex="0" :aria-label="text.runLimits">
      <table>
        <caption class="visually-hidden">{{ text.runLimits }}</caption>
        <thead>
          <tr><th v-for="column in text.runLimitColumns" :key="column" scope="col">{{ column }}</th></tr>
        </thead>
        <tbody>
          <tr v-for="environment in runners" :key="environment.name">
            <th scope="row"><a :href="href('environments', environment.name)">{{ environment.name }}</a></th>
            <td>
              <template v-if="environment.info?.limits.max_runs">
                <template v-if="editable(environment)">
                  <label :for="`${id}-r-${environment.name}`" class="visually-hidden">{{ text.runLimitOf(environment.name) }}</label>
                  <input
                    :id="`${id}-r-${environment.name}`"
                    type="number"
                    min="1"
                    :max="environment.info.limits.runs_ceiling ?? undefined"
                    :value="typed[`r/${environment.name}`] ?? environment.info.limits.max_runs"
                      @input="typed[`r/${environment.name}`] = Number(($event.target as HTMLInputElement).value)"
                  />
                  <ActionButton
                    :label="local(environment) ? text.saveLimit : text.requestLimit"
                    :name="local(environment) ? text.saveRunLimitName(environment.name) : text.requestRunLimitName(environment.name)"
                    :done="done(environment)"
                    :action="request(environment.name, 'max_runs', typed[`r/${environment.name}`] ?? environment.info.limits.max_runs)"
                  />
                </template>
                <span v-else>{{ environment.info.limits.max_runs }} <span class="detail">{{ environmentReason(environment.status) }}</span></span>
                <span v-if="environment.info.limits.runs_ceiling !== null" class="detail">{{ text.rootCeiling(environment.info.limits.runs_ceiling) }}</span>
              </template>
              <span v-else class="detail">{{ text.unknown }}</span>
            </td>
            <td>{{ running?.get(environment.name) ?? text.unknown }}</td>
          </tr>
        </tbody>
      </table>
    </div>
  </template>
</template>
