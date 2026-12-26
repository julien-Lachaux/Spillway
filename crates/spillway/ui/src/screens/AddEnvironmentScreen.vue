<script setup lang="ts">
import { nextTick, reactive, ref, useId, useTemplateRef, watch } from "vue";

import { usePerform } from "../actions";
import type { DataClient } from "../data/client";
import type { OfferedEnvironment, Role } from "../data/types";
import { href } from "../route";
import { environmentText, formText, role, roleHelp, text } from "../strings";

const props = defineProps<{ client: DataClient }>();

const form = reactive({ name: "", address: "" });
const ASKABLE = ["dev", "runner", "orchestrator"] as const;
/** Nothing ticked: the roles already set on the server stay, and nothing is asked. */
const roles = ref<Role[]>([]);
/**
 * A request replaces every role of the server: one that would remove some, or whose roles in place
 * are not known, waits for the operator. `removed` is `null` when they are not known.
 */
const replacing = ref<{ name: string; asked: Role[]; removed: Role[] | null } | null>(null);
const keep = useTemplateRef("keep");
const offered = ref<OfferedEnvironment | null>(null);
/** The operator says the fingerprint is the machine's: never ticked for them. */
const confirmed = ref(false);
const busy = ref(false);
const status = ref("");
const failure = ref<string | null>(null);
const id = useId();
const perform = usePerform();

/** What was shown belongs to what was typed then; the roles are not part of the test. */
watch(form, () => {
  offered.value = null;
  confirmed.value = false;
  status.value = "";
  failure.value = null;
});

async function attempt(during: string, call: () => Promise<void>): Promise<void> {
  if (busy.value) return;
  busy.value = true;
  failure.value = null;
  status.value = during;
  try {
    await call();
  } catch (error) {
    status.value = "";
    failure.value = error instanceof Error ? error.message : String(error);
  } finally {
    busy.value = false;
  }
}

function test(): Promise<void> {
  offered.value = null;
  confirmed.value = false;
  const asked = { ...form };
  return attempt(text.connecting, async () => {
    const found = await props.client.probeEnvironment(asked.name, asked.address);
    // The fields changed meanwhile: this answer is about another machine.
    if (asked.name !== form.name || asked.address !== form.address) return;
    offered.value = found;
    status.value = text.connected(found.version);
  });
}

async function add(): Promise<void> {
  const shown = offered.value;
  if (!shown) return;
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
      throw error;
    }
    // An environment whose actions are blocked takes no request.
    const asked = shown.blocked || roles.value.length === 0 ? null : ASKABLE.filter((r) => roles.value.includes(r));
    if (!asked) return leave(shown.name);
    const current = await rolesInPlace(shown.name);
    // `sensei` is what an environment is: no request removes it.
    const removed = current?.filter((r) => r !== "sensei" && !asked.some((a) => a === r)) ?? null;
    if (removed?.length === 0) return send(shown.name, asked);
    offered.value = null;
    status.value = "";
    replacing.value = { name: shown.name, asked, removed };
    await nextTick();
    // The choice that changes nothing has the focus.
    keep.value?.focus();
  });
}

async function rolesInPlace(name: string): Promise<Role[] | null> {
  try {
    const found = (await props.client.listEnvironments()).find((e) => e.name === name);
    return found?.status === "ok" ? (found.info?.roles ?? null) : null;
  } catch {
    return null;
  }
}

function leave(name: string): void {
  location.hash = href("environments", name);
}

/** Asked from this screen, then left: a refusal is still announced on the next one. */
async function send(name: string, asked: Role[]): Promise<void> {
  const requested = perform(
    async () => void (await props.client.requestRoles(name, asked)),
    environmentText.requested(name),
  );
  leave(name);
  await requested.catch(() => {});
}
</script>

<template>
  <div v-if="replacing" class="form">
    <div role="alert">
      <p class="reason">{{ replacing.removed
        ? environmentText.rolesRemoved(replacing.name, replacing.removed.map((r) => role[r]))
        : environmentText.rolesInPlaceUnknown(replacing.name) }}</p>
    </div>
    <p class="detail">{{ environmentText.rolesAsked(replacing.asked.map((r) => role[r])) }}</p>
    <p class="dialog-actions">
      <button ref="keep" type="button" @click="leave(replacing.name)">{{ environmentText.keepRoles }}</button>
      <button type="button" class="primary" @click="send(replacing.name, replacing.asked)">{{ environmentText.replaceRoles }}</button>
    </p>
  </div>
  <form v-if="!replacing" class="form" @submit.prevent="test">
    <p class="detail">{{ formText.environmentLead }}</p>
    <!-- This computer is always there: only a server can be added. -->
    <fieldset class="choices">
      <legend class="visually-hidden">{{ formText.kind }}</legend>
      <label class="choice">
        <input type="radio" :name="`${id}-kind`" disabled />
        <span><strong>{{ formText.localChoice }}</strong><span class="detail">{{ formText.localExists }}</span></span>
      </label>
      <label class="choice">
        <input type="radio" :name="`${id}-kind`" checked />
        <span><strong>{{ formText.sshChoice }}</strong><span class="detail">{{ formText.sshAbout }}</span></span>
      </label>
    </fieldset>

    <label :for="`${id}-name`">{{ formText.name }}</label>
    <input :id="`${id}-name`" v-model.trim="form.name" type="text" required maxlength="63" autocomplete="off" spellcheck="false" :aria-describedby="`${id}-name-hint`" />
    <p :id="`${id}-name-hint`" class="detail">{{ formText.nameHint }}</p>

    <label :for="`${id}-address`">{{ formText.address }}</label>
    <input :id="`${id}-address`" v-model.trim="form.address" type="text" required maxlength="255" autocomplete="off" spellcheck="false" :aria-describedby="`${id}-key`" />
    <p :id="`${id}-key`" class="detail">{{ formText.addressHint }}</p>

    <fieldset class="choices" :aria-describedby="`${id}-roles-hint`">
      <legend>{{ environmentText.rolesLegend }}</legend>
      <p :id="`${id}-roles-hint`" class="detail">{{ environmentText.rolesAtAdd }}</p>
      <label v-for="name in ASKABLE" :key="name" class="choice">
        <input v-model="roles" type="checkbox" :value="name" />
        <span><strong>{{ role[name] }}</strong><span class="detail">{{ roleHelp[name] }}</span></span>
      </label>
      <label class="choice">
        <input type="checkbox" disabled />
        <span><strong>{{ role.sensei }}</strong><span class="detail">{{ environmentText.senseiLocal }}</span></span>
      </label>
    </fieldset>

    <p><button type="submit" :aria-disabled="busy">{{ text.testConnection }}</button></p>
  </form>
  <p role="status">{{ status }}</p>
  <p v-if="failure" role="alert" class="reason">{{ text.actionFailed(failure) }}</p>

  <form v-if="offered" class="form" @submit.prevent="add">
    <dl>
      <dt>{{ text.fingerprint }}</dt>
      <dd class="mono">{{ offered.fingerprint }}</dd>
    </dl>
    <p class="detail">{{ text.howToCheck }}</p>
    <p v-if="offered.blocked" class="reason">{{ text.blockedAfter(offered.blocked) }}</p>
    <label class="check">
      <input v-model="confirmed" type="checkbox" />
      {{ text.confirmFingerprint }}
    </label>
    <p><button type="submit" class="primary" :aria-disabled="busy || !confirmed">{{ offered.blocked ? text.addAnyway : text.add }}</button></p>
  </form>
</template>
