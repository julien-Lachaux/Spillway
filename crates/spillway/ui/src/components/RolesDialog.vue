<script setup lang="ts">
import { computed, reactive, ref, useId, watch } from "vue";

import type { DataClient } from "../data/client";
import type { EnvironmentSnapshot, Orchestrator, Role, Run } from "../data/types";
import { environmentText, role, roleHelp } from "../strings";
import SettingDialog from "./SettingDialog.vue";

/** `sensei` is what an environment is, not something asked. */
const ASKABLE = ["dev", "runner", "orchestrator"] as const;
type Askable = (typeof ASKABLE)[number];

const props = defineProps<{
  client: DataClient;
  environment: EnvironmentSnapshot & { name: string };
  blocked?: string;
  /** The runs of its queue now; `null`: not known. */
  queue: Run[] | null;
  /** The environments that send their runs here. */
  senders: string[];
  orchestrator: Orchestrator | undefined;
}>();

const id = useId();
const local = computed(() => props.environment.info?.kind === "local");
const current = computed<Role[]>(() => props.environment.info?.roles ?? []);
const chosen = reactive<Record<Askable, boolean>>({ dev: false, runner: false, orchestrator: false });
/** The operator removes the orchestrator without knowing its state. */
const confirmed = ref(false);
function reset(): void {
  confirmed.value = false;
  for (const name of ASKABLE) chosen[name] = current.value.includes(name);
}
const asked = computed(() => ASKABLE.filter((name) => chosen[name]));
const removes = (name: Askable) => current.value.includes(name) && !chosen[name];

/** What is already known to be refused, under the role it concerns. The environment judges. */
const refusals = computed(() => {
  const found: Partial<Record<Askable, string[]>> = {};
  const workspaces = props.environment.workspaces?.length ?? 0;
  if (removes("dev") && workspaces) found.dev = [environmentText.devHolds(workspaces)];
  if (removes("runner")) {
    const runs = props.queue?.filter((r) => r.state === "waiting" || r.state === "running").length ?? 0;
    const why = [
      ...(runs ? [environmentText.runnerQueued(runs)] : []),
      ...(props.senders.length ? [environmentText.runnerFeeds(props.senders)] : []),
    ];
    if (why.length) found.runner = why;
  }
  const running = props.orchestrator?.state === "running" ? props.orchestrator.projects : [];
  if (removes("orchestrator") && running.length) {
    found.orchestrator = [environmentText.orchestratorRuns(running)];
  }
  return found;
});
/** Not listed, or silent: it may run projects. */
const unknown = computed(
  () => removes("orchestrator") && (props.orchestrator === undefined || props.orchestrator.state === "unknown"),
);
watch(unknown, () => (confirmed.value = false));
const none = computed(() => asked.value.length === 0);
const unchanged = computed(() => ASKABLE.every((name) => chosen[name] === current.value.includes(name)));
const held = computed(
  () =>
    unchanged.value ||
    none.value ||
    Object.keys(refusals.value).length > 0 ||
    (unknown.value && !confirmed.value),
);
</script>

<template>
  <SettingDialog
    :label="environmentText.edit"
    :name="environmentText.editRoles"
    :blocked="blocked"
    :title="environmentText.rolesTitle(environment.name)"
    :lead="local ? environmentText.rolesLocal : environmentText.rolesRemote(environment.name)"
    :submit="environmentText.apply"
    :choice="asked.join(',')"
    :held="held"
    :done="local ? environmentText.rolesSaved(environment.name) : environmentText.requested(environment.name)"
    :action="() => client.requestRoles(environment.name, asked)"
    @open="reset"
  >
    <fieldset class="choices">
      <legend class="visually-hidden">{{ environmentText.rolesLegend }}</legend>
      <p v-if="current.includes('sensei')" class="detail">{{ environmentText.senseiStays }}</p>
      <div v-for="name in ASKABLE" :key="name" class="field">
        <label class="choice">
          <input
            v-model="chosen[name]"
            type="checkbox"
            :aria-labelledby="`${id}-${name}`"
            :aria-describedby="`${id}-${name}-help ${id}-${name}-why`"
            :aria-invalid="refusals[name] !== undefined"
          />
          <span>
            <strong :id="`${id}-${name}`">{{ role[name] }}</strong>
            <span :id="`${id}-${name}-help`" class="detail"> {{ roleHelp[name] }}</span>
          </span>
        </label>
        <div :id="`${id}-${name}-why`" role="alert">
          <p v-for="why in refusals[name] ?? []" :key="why" class="reason">{{ why }}</p>
        </div>
      </div>
      <template v-if="unknown">
        <p :id="`${id}-unknown`" role="alert" class="reason">{{ environmentText.orchestratorUnknown }}</p>
        <label class="check">
          <input v-model="confirmed" type="checkbox" :aria-describedby="`${id}-unknown`" />
          {{ environmentText.orchestratorConfirm }}
        </label>
      </template>
      <p v-if="none" role="alert" class="reason">{{ environmentText.keepOneRole }}</p>
    </fieldset>
  </SettingDialog>
</template>
