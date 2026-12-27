<script setup lang="ts">
// The repositories whose agents may run without isolation on an environment: the list lives there.
import { computed, onUnmounted, ref, shallowRef, watch } from "vue";

import type { DataClient } from "../data/client";
import type { EnvironmentSnapshot, TrackedTask, Trust, TrustedRepository } from "../data/types";
import { explain, type Explained } from "../failure";
import { isShared, shortName } from "../model";
import { href } from "../route";
import { agentModeText, trustText as words } from "../strings";
import { isIsolated } from "../trust";
import BaseBanner from "./BaseBanner.vue";
import BaseButton from "./BaseButton.vue";
import FailureNote from "./FailureNote.vue";
import StatePill from "./StatePill.vue";
import TechnicalDetail from "./TechnicalDetail.vue";
import TrustDialog from "./TrustDialog.vue";

const props = defineProps<{
  client: DataClient;
  environment: EnvironmentSnapshot & { name: string };
  tasks: TrackedTask[];
}>();

const trust = shallowRef<Trust | null>(null);
const failure = shallowRef<Explained | null>(null);
const asked = ref<TrustedRepository | null>(null);
/** The last answer wins; none once the page is left. */
let turn = 0;

async function load(): Promise<void> {
  const mine = ++turn;
  if (props.environment.status !== "ok") {
    trust.value = null;
    failure.value = null;
    return;
  }
  try {
    const answer = await props.client.trustedRepositories(props.environment.name);
    if (mine !== turn) return;
    trust.value = answer;
    failure.value = null;
  } catch (error) {
    if (mine !== turn) return;
    trust.value = null;
    failure.value = explain(error);
  }
}
watch(() => props.environment, load, { immediate: true });
onUnmounted(() => turn++);

const shared = computed(() => isShared(props.environment));
const rows = computed(() =>
  (trust.value?.repositories ?? []).map((one) => {
    const isolated = isIsolated(one.mode);
    const refused = !one.trusted && one.mode === "standard";
    const absent = one.project === null;
    return {
      one,
      refused,
      state: absent ? words.state.absent : one.trusted ? words.state.trusted : words.state.untrusted,
      severity: absent ? ("warning" as const) : one.trusted ? ("ok" as const) : refused ? ("danger" as const) : ("none" as const),
      effect: absent ? words.effect.absent : one.trusted ? words.effect.trusted : isolated ? words.effect.isolated : words.effect.unknown,
      mode: one.mode ? words.mode(agentModeText.name[one.mode]) : words.modeUnknown,
    };
  }),
);
const running = (project: string | null) =>
  props.tasks.filter(
    ({ task }) => task.state === "running" && shortName(task.project) === shortName(project ?? "") && task.environment === props.environment.name,
  ).length;
</script>

<template>
  <section aria-labelledby="trusted-repositories">
    <h2 id="trusted-repositories" tabindex="-1">{{ words.title }}</h2>
    <p class="detail">{{ words.about }}</p>
    <BaseBanner v-if="environment.address === null" severity="warning">
      <p><strong>{{ words.localTitle }}</strong> {{ words.localDetail }}</p>
    </BaseBanner>
    <p v-if="failure"><FailureNote :failure="failure" /></p>
    <p v-else-if="environment.status !== 'ok'" class="detail">{{ words.silent }}</p>
    <p v-else-if="trust === null" role="status" class="detail">{{ words.reading }}</p>
    <template v-else>
      <BaseBanner v-if="trust.problem" severity="danger">
        <div>
          <p><strong>{{ words.problemTitle }}</strong> {{ words.problemDetail }}</p>
          <p><TechnicalDetail :words="trust.problem" /></p>
        </div>
      </BaseBanner>
      <p v-if="rows.length === 0" class="detail">{{ words.none }}</p>
      <div v-else class="scroll" role="region" tabindex="0" :aria-label="words.caption(environment.name)">
        <table>
          <caption class="visually-hidden">{{ words.caption(environment.name) }}</caption>
          <thead>
            <tr>
              <th v-for="column in words.columns" :key="column" scope="col">{{ column }}</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="{ one, refused, state, severity, effect, mode } in rows" :key="one.repository">
              <th scope="row">
                <code>{{ one.repository }}</code>
                <span v-if="one.project === null" class="detail">{{ words.notThere }}</span>
                <span v-else class="detail"><a :href="href('projects', one.project)">{{ one.project }}</a> · {{ mode }}</span>
              </th>
              <td><StatePill :severity="severity">{{ state }}</StatePill></td>
              <td>
                <template v-if="refused"><strong>{{ words.effect.refusedTitle }}</strong>{{ ` ${words.effect.refused}` }}</template>
                <template v-else>{{ effect }}<template v-if="one.trusted && one.project !== null && shared">{{ ` ${words.effect.shared}` }}</template></template>
              </td>
              <td>
                <span class="action">
                  <BaseButton
                    :look="refused ? undefined : 'ghost'"
                    aria-haspopup="dialog"
                    :name="(one.trusted ? words.untrustName : words.trustName)(one.repository, environment.name)"
                    @click="asked = one"
                  >
                    {{ one.trusted ? words.untrust : words.trust }}
                  </BaseButton>
                  <a v-if="refused && one.project" class="btn ghost" :href="href('projects', one.project)" :aria-label="words.changeModeName(one.project)">{{ words.changeMode }}</a>
                </span>
              </td>
            </tr>
          </tbody>
        </table>
      </div>
    </template>
    <TrustDialog
      v-if="asked"
      :client="client"
      :environment="environment"
      :repository="asked"
      :running="running(asked.project)"
      @close="asked = null"
    />
  </section>
</template>
