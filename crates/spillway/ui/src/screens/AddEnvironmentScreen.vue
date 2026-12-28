<script setup lang="ts">
// The form of a new environment, inside its dialog: the machine and its roles, then what it
// presents, to be confirmed. Nothing is added before that.
import { nextTick, reactive, ref, useId, useTemplateRef, watch } from "vue";

import { usePerform } from "../actions";
import BaseBanner from "../components/BaseBanner.vue";
import BaseButton from "../components/BaseButton.vue";
import CheckBox from "../components/CheckBox.vue";
import ChoiceCard from "../components/ChoiceCard.vue";
import DialogAction from "../components/DialogAction.vue";
import type { DataClient } from "../data/client";
import type { OfferedEnvironment, Role } from "../data/types";
import { CommandFailure, explain, type Explained } from "../failure";
import { href } from "../route";
import { envSettingsText, formText as say, role, roleHelp, text } from "../strings";
import FormField from "../components/FormField.vue";
import TechnicalDetail from "../components/TechnicalDetail.vue";
import TextInput from "../components/TextInput.vue";

const props = defineProps<{ client: DataClient }>();

type Field = "name" | "address" | "roles";
const ROLES = ["dev", "runner", "orchestrator"] as const satisfies Role[];
/** The field to look at again after a refusal of the core. */
const fieldOf: Record<string, Field> = {
  name_taken: "name",
  invalid_request: "address",
  server_unknown: "address",
  ssh_key_refused: "address",
};

const step = ref<"form" | "confirm" | "replace" | "roles">("form");
const form = reactive({ name: "", address: "", roles: ["dev"] as Role[] });
const offered = ref<OfferedEnvironment | null>(null);
/** The operator says the fingerprint is the machine's: never ticked for them. */
const confirmed = ref(false);
const busy = ref(false);
const status = ref("");
const failure = ref<(Explained & { field: Field | null }) | null>(null);
const heading = useTemplateRef("heading");
const id = useId();
const perform = usePerform();
/**
 * A request replaces every role of the server: one that would remove some, or whose roles in place
 * are not known, waits for the operator. `null`: they are not known.
 */
const removed = ref<Role[] | null>(null);
const keep = useTemplateRef("keep");
const banner = useTemplateRef("banner");
const again = useTemplateRef("again");

watch(form, () => {
  status.value = "";
  failure.value = null;
});

const refusal = (field: Field) => (failure.value?.field === field ? failure.value : null);
const describedBy = (field: Field) => (refusal(field) ? `${id}-${field}-refused ${id}-${field}-hint` : `${id}-${field}-hint`);

async function refuse(field: Field | null, why: Explained): Promise<void> {
  status.value = "";
  failure.value = { ...why, field };
  await nextTick();
  // The form may be longer than the window: what has the focus, then the reason, are brought in sight.
  const control = field && document.getElementById(`${id}-${field}`);
  control?.focus();
  const focused = document.activeElement;
  // With the edge of the dialog, for the ring around a button.
  (focused?.closest(".dialog-actions") ?? focused)?.scrollIntoView?.({ block: "nearest" });
  // The hint of a field ends what is said about it.
  const reason = field ? document.getElementById(`${id}-${field}-hint`) : (banner.value?.$el as HTMLElement | undefined);
  reason?.scrollIntoView?.({ block: "nearest" });
}

async function go(to: typeof step.value): Promise<void> {
  step.value = to;
  await nextTick();
  (heading.value ?? document.getElementById(`${id}-name`))?.focus();
}

function leave(name: string): void {
  if (!busy.value) location.hash = href("environments", name);
}

/** As the core: checked here first, so that a mistake is told at once and at its field. */
function mistake(): [Field, string] | null {
  if (form.name === "local") return ["name", say.localName];
  if (!/^[a-z0-9][a-z0-9-]*$/.test(form.name)) return ["name", say.badName];
  if (!/^([\w.][\w.-]*@)?[\w.][\w.-]*$/.test(form.address)) return ["address", say.badAddress];
  if (form.roles.length === 0) return ["roles", say.noRole];
  return null;
}

async function attempt(during: string, call: () => Promise<void>): Promise<void> {
  if (busy.value) return;
  busy.value = true;
  failure.value = null;
  status.value = during;
  try {
    await call();
  } catch (error) {
    const field = step.value === "form" && error instanceof CommandFailure ? fieldOf[error.code] : undefined;
    await refuse(field ?? null, explain(error));
  } finally {
    busy.value = false;
  }
}

async function test(): Promise<void> {
  if (busy.value) return;
  const wrong = mistake();
  if (wrong) return refuse(wrong[0], { text: wrong[1], detail: null });
  const asked = { name: form.name, address: form.address };
  await attempt(text.connecting, async () => {
    const found = await props.client.probeEnvironment(asked.name, asked.address);
    // The fields changed meanwhile: this answer is about another machine.
    if (asked.name !== form.name || asked.address !== form.address) return;
    offered.value = found;
    confirmed.value = false;
    status.value = text.connected(found.version);
    await go("confirm");
  });
}

function back(): void {
  if (busy.value) return;
  offered.value = null;
  confirmed.value = false;
  status.value = "";
  failure.value = null;
  void go("form");
}

async function rolesInPlace(name: string): Promise<Role[] | null> {
  try {
    const found = (await props.client.listEnvironments()).find((e) => e.name === name);
    return found?.status === "ok" ? (found.info?.roles ?? null) : null;
  } catch {
    return null;
  }
}

async function requestRoles(name: string): Promise<void> {
  await perform(
    async () => void (await props.client.requestRoles(name, [...form.roles])),
    say.rolesRequested(name),
  );
  location.hash = href("environments", name);
}

/** Once the environment is added: nothing it has is removed without the operator's word. */
async function askRoles(name: string): Promise<void> {
  const current = await rolesInPlace(name);
  // `sensei` is what an environment is: no request removes it.
  const lost = current?.filter((r) => r !== "sensei" && !form.roles.includes(r)) ?? null;
  if (lost?.length === 0) return requestRoles(name);
  removed.value = lost;
  status.value = "";
  step.value = "replace";
  await nextTick();
  // The choice that changes nothing has the focus.
  keep.value?.focus();
}

async function replace(): Promise<void> {
  await attempt(text.connecting, async () => {
    try {
      await requestRoles(form.name);
    } catch (error) {
      await go("roles");
      throw error;
    }
  });
}

async function add(): Promise<void> {
  const shown = offered.value;
  if (!shown || busy.value) return;
  if (!confirmed.value) {
    status.value = text.confirmFirst;
    return;
  }
  await attempt(text.adding, async () => {
    try {
      await perform(
        async () => void (await props.client.addEnvironment(shown.name, shown.address, shown.fingerprint)),
        text.environmentAdded(shown.name),
      );
    } catch (error) {
      // What was confirmed no longer holds: it is to be tested and confirmed again.
      offered.value = null;
      confirmed.value = false;
      await go("form");
      // Next to the reason, which is at the end of the form.
      again.value?.focus();
      throw error;
    }
    if (shown.blocked) {
      location.hash = href("environments", shown.name);
      return;
    }
    try {
      await askRoles(shown.name);
    } catch (error) {
      // It is added all the same: only the roles are left to do.
      await go("roles");
      throw error;
    }
  });
}
</script>

<template>
  <form v-if="step === 'form'" :id="`${id}-test`" class="form" novalidate @submit.prevent="test">
    <p class="detail">{{ say.environmentLead }}</p>
    <!-- This computer is always there: only a server can be added. -->
    <fieldset class="choices">
      <legend class="visually-hidden">{{ say.kind }}</legend>
      <ChoiceCard model-value="ssh" value="local" :name="`${id}-kind`" disabled>
        <strong>{{ say.localChoice }}</strong>
        <span class="detail">{{ say.localExists }}</span>
      </ChoiceCard>
      <ChoiceCard model-value="ssh" value="ssh" :name="`${id}-kind`">
        <strong>{{ say.sshChoice }}</strong>
        <span class="detail">{{ say.sshAbout }}</span>
      </ChoiceCard>
    </fieldset>

    <FormField
      v-for="name in (['name', 'address'] as const)"
      :id="`${id}-${name}`"
      :key="name"
      :label="say[name]"
      :hint="name === 'name' ? say.nameHint : say.addressHint"
      :error="refusal(name)?.text"
    >
      <template #default="field">
        <TextInput
          v-bind="field"
          v-model.trim="form[name]"
          required
          :maxlength="name === 'name' ? 63 : 255"
          autocomplete="off"
          autocapitalize="off"
          spellcheck="false"
        />
      </template>
      <template v-if="failure?.detail" #error>
        <p><TechnicalDetail :words="failure.detail" /></p>
      </template>
    </FormField>

    <fieldset :id="`${id}-roles`" class="choices" tabindex="-1" :aria-describedby="describedBy('roles')">
      <legend>{{ say.roles }}</legend>
      <CheckBox v-for="name in ROLES" :key="name" :id="`${id}-role-${name}`" v-model="form.roles" :value="name">
        <span><strong>{{ role[name] }}</strong> <span class="detail">{{ roleHelp[name] }}</span></span>
      </CheckBox>
      <CheckBox disabled>
        <span><strong>{{ role.sensei }}</strong> <span class="detail">{{ say.senseiOnlyLocal }}</span></span>
      </CheckBox>
      <p v-if="refusal('roles')" :id="`${id}-roles-refused`" role="alert" class="reason">{{ failure!.text }}</p>
      <p :id="`${id}-roles-hint`" class="detail">{{ say.rolesHint }}</p>
    </fieldset>

    <BaseBanner v-if="failure && !failure.field" ref="banner">
      <div role="alert"><p><strong>{{ failure.text }}</strong></p></div>
      <p v-if="failure.detail"><TechnicalDetail :words="failure.detail" /></p>
    </BaseBanner>
    <DialogAction>
      <BaseButton ref="again" type="submit" look="primary" :form="`${id}-test`" :unavailable="busy">{{ text.testConnection }}</BaseButton>
    </DialogAction>
  </form>

  <form v-else-if="step === 'confirm' && offered" :id="`${id}-add`" class="form" @submit.prevent="add">
    <h2 ref="heading" tabindex="-1">{{ say.confirmTitle }}</h2>
    <dl>
      <dt>{{ say.name }}</dt>
      <dd class="mono">{{ offered.name }}</dd>
      <dt>{{ say.address }}</dt>
      <dd class="mono">{{ offered.address }}</dd>
      <dt>{{ say.target }}</dt>
      <dd class="mono">{{ say.targetValue(offered.target.user, offered.target.server, offered.target.port) }}</dd>
      <dt>{{ say.roles }}</dt>
      <dd>{{ form.roles.map((name) => role[name]).join(", ") }}</dd>
      <dt>{{ text.fingerprint }}</dt>
      <dd class="mono">{{ offered.fingerprint }}</dd>
    </dl>
    <p class="detail">{{ text.howToCheck }}</p>
    <BaseBanner v-if="offered.blocked" severity="warning">
      <p>{{ text.blockedAfter(offered.blocked) }}</p>
      <p>{{ say.rolesBlocked }}</p>
    </BaseBanner>
    <CheckBox v-model="confirmed">
      {{ text.confirmFingerprint }}
    </CheckBox>
    <DialogAction>
      <BaseButton :unavailable="busy" @click="back">{{ say.back }}</BaseButton>
      <BaseButton type="submit" look="primary" :form="`${id}-add`" :unavailable="busy || !confirmed">{{ offered.blocked ? text.addAnyway : text.add }}</BaseButton>
    </DialogAction>
  </form>

  <div v-else-if="step === 'replace'" class="form">
    <div role="alert">
      <p class="reason">{{ removed
        ? envSettingsText.rolesRemoved(form.name, removed.map((r) => role[r]))
        : envSettingsText.rolesInPlaceUnknown(form.name) }}</p>
    </div>
    <p class="detail">{{ envSettingsText.rolesAsked(form.roles.map((r) => role[r])) }}</p>
    <DialogAction>
      <BaseButton ref="keep" :unavailable="busy" @click="leave(form.name)">{{ envSettingsText.keepRoles }}</BaseButton>
      <BaseButton look="primary" :unavailable="busy" @click="replace">{{ envSettingsText.replaceRoles }}</BaseButton>
    </DialogAction>
  </div>

  <template v-else-if="step === 'roles'">
    <h2 ref="heading" tabindex="-1">{{ say.rolesFailedTitle(form.name) }}</h2>
    <BaseBanner v-if="failure" ref="banner">
      <div role="alert"><p>{{ failure.text }}</p></div>
      <p v-if="failure.detail"><TechnicalDetail :words="failure.detail" /></p>
    </BaseBanner>
    <p class="actions">
      <a class="btn" :href="href('environments', form.name)">{{ say.openEnvironment }}</a>
      <BaseButton look="primary" :unavailable="busy" @click="attempt(text.connecting, () => askRoles(form.name))">
        {{ say.retryRoles }}
      </BaseButton>
    </p>
  </template>
  <p role="status">{{ status }}</p>
</template>
