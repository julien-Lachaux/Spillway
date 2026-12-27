<script setup lang="ts">
import { computed, reactive, useId } from "vue";

import type { DataClient } from "../data/client";
import type { EnvironmentSnapshot } from "../data/types";
import { useLoad } from "../load";
import { envSettingsText, text } from "../strings";
import BaseCard from "./BaseCard.vue";
import SettingDialog from "./SettingDialog.vue";
import StatePill from "./StatePill.vue";

/** As `spillway-env` checks an address. */
const ADDRESS = /^[A-Za-z0-9._+-]+@[A-Za-z0-9.-]+$/;
const FORGES = ["github", "gitlab"] as const;

const props = defineProps<{
  client: DataClient;
  environment: EnvironmentSnapshot & { name: string };
  blocked?: string;
}>();

const id = useId();
const status = useLoad(async () =>
  props.environment.status === "ok" ? props.client.identityStatus(props.environment.name) : null,
);
const rows = computed(() => {
  const found = status.value;
  return [
    [envSettingsText.operator, found?.operator_set],
    [envSettingsText.githubEmail, found?.emails.github],
    [envSettingsText.gitlabEmail, found?.emails.gitlab],
  ] as const;
});

/** Typed here, sent once, never read back. */
const typed = reactive({ github: "", gitlab: "" });
function clear(): void {
  typed.github = "";
  typed.gitlab = "";
}
const invalid = (value: string) => value !== "" && !(value.length <= 254 && ADDRESS.test(value));
const held = computed(() => FORGES.some((forge) => typed[forge] === "" || invalid(typed[forge])));
const placeholder = (forge: (typeof FORGES)[number]) =>
  status.value?.emails[forge] ? envSettingsText.addressSet : envSettingsText.addressExample;
</script>

<template>
  <BaseCard aria-labelledby="card-identity">
    <div class="card-head">
      <h2 id="card-identity">{{ envSettingsText.identity }}</h2>
      <SettingDialog
        :label="envSettingsText.configure"
        :name="envSettingsText.configureIdentity"
        :blocked="blocked"
        :title="envSettingsText.identityTitle(environment.name)"
        :lead="envSettingsText.identityLead"
        :submit="envSettingsText.save"
        :choice="`${typed.github} ${typed.gitlab}`"
        :held="held"
        :done="envSettingsText.identitySaved"
        :action="() => client.setUpIdentity(environment.name, typed.github, typed.gitlab)"
        @open="clear"
      >
        <p class="detail">{{ envSettingsText.identityBoth }}</p>
        <div v-for="forge in FORGES" :key="forge" class="field">
          <label :for="`${id}-${forge}`">{{ envSettingsText.addressLabel[forge] }}</label>
          <input
            :id="`${id}-${forge}`"
            v-model.trim="typed[forge]"
            type="email"
            required
            autocomplete="off"
            spellcheck="false"
            :placeholder="placeholder(forge)"
            :aria-invalid="invalid(typed[forge])"
            :aria-describedby="`${id}-${forge}-why`"
          />
          <p :id="`${id}-${forge}-why`" class="reason">{{ invalid(typed[forge]) ? envSettingsText.addressInvalid : "" }}</p>
        </div>
        <p class="detail">{{ envSettingsText.noreply }}</p>
      </SettingDialog>
    </div>
    <p v-if="status === undefined" role="status" class="detail">{{ text.loading }}</p>
    <p v-else-if="status === null" class="detail">{{ envSettingsText.identityUnknown }}</p>
    <dl v-else>
      <template v-for="[label, set] in rows" :key="label">
        <dt>{{ label }}</dt>
        <dd>
          <StatePill :severity="set ? 'ok' : 'none'">{{ set ? envSettingsText.defined : envSettingsText.undefined }}</StatePill>
        </dd>
      </template>
      <dt>{{ envSettingsText.configOnly }}</dt>
      <dd>
        <StatePill :severity="status.use_config_only ? 'ok' : 'warning'">{{ status.use_config_only ? envSettingsText.yes : envSettingsText.no }}</StatePill>
      </dd>
    </dl>
    <p v-if="status && !status.operator_set" class="detail">{{ envSettingsText.operatorHint }}</p>
    <p class="detail">{{ envSettingsText.signature }}</p>
  </BaseCard>
</template>
