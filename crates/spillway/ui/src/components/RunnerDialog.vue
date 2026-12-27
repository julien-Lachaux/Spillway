<script setup lang="ts">
import { computed, ref } from "vue";

import type { DataClient } from "../data/client";
import type { EnvironmentSnapshot } from "../data/types";
import { hasRole } from "../model";
import { environmentStatus, envSettingsText } from "../strings";
import FormField from "./FormField.vue";
import SelectBox from "./SelectBox.vue";
import SettingDialog from "./SettingDialog.vue";

const props = defineProps<{
  client: DataClient;
  environments: EnvironmentSnapshot[];
  environment: EnvironmentSnapshot & { name: string };
  blocked?: string;
}>();

const local = computed(() => props.environment.info?.kind === "local");
const current = computed(() => props.environment.info?.runner ?? "");
const chosen = ref("");
/** The other runners, and the one in force even when the client does not list it. */
const options = computed(() => {
  const runners = props.environments.flatMap((e) =>
    e.name !== null && e.name !== props.environment.name && hasRole(e, "runner")
      ? [{ value: e.name, label: e.status === "ok" ? e.name : `${e.name} · ${environmentStatus[e.status]}` }]
      : [],
  );
  if (current.value && !runners.some((o) => o.value === current.value)) {
    runners.push({ value: current.value, label: current.value });
  }
  return [{ value: "", label: envSettingsText.noRunner }, ...runners];
});
/** `spillway-env` accepts no runner it cannot verify: only root attaches another. */
const refused = computed(
  () =>
    chosen.value !== "" && chosen.value !== current.value && chosen.value !== props.environment.info?.name,
);
</script>

<template>
  <SettingDialog
    :label="envSettingsText.edit"
    :name="envSettingsText.editRunner"
    :blocked="blocked"
    :title="envSettingsText.runnerTitle(environment.name)"
    :lead="local ? envSettingsText.runnerLocal : envSettingsText.runnerRemote(environment.name)"
    :submit="envSettingsText.apply"
    :choice="chosen"
    :held="chosen === current || refused"
    :done="local ? envSettingsText.runnerSaved(environment.name) : envSettingsText.requested(environment.name)"
    :action="() => client.requestRunner(environment.name, chosen || null)"
    @open="chosen = current"
  >
    <div class="field">
      <FormField
        :label="envSettingsText.runner"
        :error="refused ? envSettingsText.runnerNeedsRoot(chosen, environment.name) : undefined"
        :hint="options.length === 1 ? envSettingsText.noOtherRunner : undefined"
        v-slot="field"
      >
        <SelectBox
          v-bind="field"
          v-model="chosen"
          :options="options"
        />
      </FormField>
    </div>
  </SettingDialog>
</template>
