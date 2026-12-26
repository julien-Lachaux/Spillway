<script setup lang="ts">
import { computed, reactive, useId } from "vue";

import type { DataClient } from "../data/client";
import type { EnvironmentSnapshot } from "../data/types";
import { useLoad } from "../load";
import { environmentText, text } from "../strings";
import SettingDialog from "./SettingDialog.vue";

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
    [environmentText.operator, found?.operator_set],
    [environmentText.githubEmail, found?.emails.github],
    [environmentText.gitlabEmail, found?.emails.gitlab],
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
  status.value?.emails[forge] ? environmentText.addressSet : environmentText.addressExample;
</script>

<template>
  <section class="card" aria-labelledby="card-identity">
    <div class="card-head">
      <h2 id="card-identity">{{ environmentText.identity }}</h2>
      <SettingDialog
        :label="environmentText.configure"
        :name="environmentText.configureIdentity"
        :blocked="blocked"
        :title="environmentText.identityTitle(environment.name)"
        :lead="environmentText.identityLead"
        :submit="environmentText.save"
        :choice="`${typed.github} ${typed.gitlab}`"
        :held="held"
        :done="environmentText.identitySaved"
        :action="() => client.setUpIdentity(environment.name, typed.github, typed.gitlab)"
        @open="clear"
      >
        <p class="detail">{{ environmentText.identityBoth }}</p>
        <div v-for="forge in FORGES" :key="forge" class="field">
          <label :for="`${id}-${forge}`">{{ environmentText.addressLabel[forge] }}</label>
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
          <p :id="`${id}-${forge}-why`" class="reason">{{ invalid(typed[forge]) ? environmentText.addressInvalid : "" }}</p>
        </div>
        <p class="detail">{{ environmentText.noreply }}</p>
      </SettingDialog>
    </div>
    <p v-if="status === undefined" role="status" class="detail">{{ text.loading }}</p>
    <p v-else-if="status === null" class="detail">{{ environmentText.identityUnknown }}</p>
    <dl v-else>
      <template v-for="[label, set] in rows" :key="label">
        <dt>{{ label }}</dt>
        <dd>
          <span class="badge" :data-severity="set ? 'ok' : undefined">{{ set ? environmentText.defined : environmentText.undefined }}</span>
        </dd>
      </template>
      <dt>{{ environmentText.configOnly }}</dt>
      <dd>
        <span class="badge" :data-severity="status.use_config_only ? 'ok' : 'warning'">{{ status.use_config_only ? environmentText.yes : environmentText.no }}</span>
      </dd>
    </dl>
    <p v-if="status && !status.operator_set" class="detail">{{ environmentText.operatorHint }}</p>
    <p class="detail">{{ environmentText.signature }}</p>
  </section>
</template>
