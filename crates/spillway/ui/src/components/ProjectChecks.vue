<script setup lang="ts">
// What a deployment needs, looked at one after the other. Nothing is created here: the first thing
// missing stops the list, and comes with what repairs it.
import { computed, onMounted, onUnmounted, ref } from "vue";

import type { DataClient } from "../data/client";
import type { GithubPage, Passed, Preflight, Wanted } from "../data/types";
import { CommandFailure, explain, type Explained } from "../failure";
import BaseButton from "./BaseButton.vue";
import type { KeyTask } from "./WorkstationKey.vue";
import { href } from "../route";
import { checksText } from "../strings";
import TechnicalDetail from "./TechnicalDetail.vue";
import StateSign from "./StateSign.vue";

const props = defineProps<{ client: DataClient; environment: string; wanted: Wanted }>();
/** Whether everything holds. */
const ready = defineModel<boolean>("ready", { required: true });
const running = defineModel<boolean>("running", { required: true });

/** The key of the workstation is to be dealt with, in the place of the list. */
const emit = defineEmits<{ key: [task: KeyTask, file: string | null] }>();

const CHECKS: Preflight[] = ["tools", "release", "git", "permission", "environment"];
const TOOL = "spillway-project";

const passed = ref<Passed[]>([]);
const failure = ref<(Explained & { code: string; subject: string | null }) | null>(null);
/** What a repair says: it changes nothing in the list by itself. */
const note = ref("");
const repairing = ref(false);
let left = false;
onUnmounted(() => (left = true));

async function run(): Promise<void> {
  if (running.value) return;
  running.value = true;
  ready.value = false;
  passed.value = [];
  failure.value = null;
  note.value = "";
  try {
    for (const check of CHECKS) {
      const answer = await props.client.checkProject(check, props.environment, props.wanted);
      if (left) return;
      passed.value.push(answer);
    }
    ready.value = true;
  } catch (error) {
    const known = error instanceof CommandFailure ? error : null;
    failure.value = { ...explain(error), code: known?.code ?? "", subject: known?.subject ?? null };
  } finally {
    running.value = false;
  }
}

interface Repair {
  label: string;
  external?: boolean;
  /** Another screen, instead of an action. */
  to?: string;
  act?: () => Promise<void>;
}

const open = (page: GithubPage) => async () => {
  await props.client.openGithubPage(page);
  note.value = checksText.thenCheck;
};

const repair = computed<Repair | null>(() => {
  const found = failure.value;
  if (!found) return null;
  switch (found.code) {
    case "program_missing":
    case "program_version":
    case "program_unsafe":
      return found.subject === TOOL
        ? { label: checksText.install(TOOL), act: async () => (await props.client.installProjectTool(), await again()) }
        : null;
    case "release_missing":
      return { label: checksText.versions, to: href("configuration", "versions") };
    case "git_host_unknown":
      return { label: checksText.trust, act: async () => (await props.client.trustGithub(), await again()) };
    case "git_identity_missing":
      return { label: checksText.identity, to: href("environments", "local") };
    case "git_key_missing":
      return { label: checksText.createKey, act: async () => emit("key", "create", null) };
    case "git_key_locked":
      return { label: checksText.openKey, act: async () => emit("key", "open", found.subject) };
    case "git_key_no_public":
      return { label: checksText.recoverKey, act: async () => emit("key", "recover", found.subject) };
    case "git_key_refused":
      return {
        label: checksText.copyKey,
        external: true,
        act: async () => {
          const key = await props.client.workstationKey();
          if (key === null) {
            note.value = checksText.noKey;
            return;
          }
          await navigator.clipboard.writeText(key);
          await open("ssh-key")();
        },
      };
    case "app_not_installed":
    case "repository_hidden":
      return { label: checksText.installations, external: true, act: open("installations") };
    case "app_cannot_create":
      return { label: checksText.permissions, external: true, act: open("permissions") };
    case "repository_exists":
      return found.subject ? { label: checksText.link, to: href("new-project", found.subject) } : null;
    default:
      return null;
  }
});

/** The repair is still under way for the button, but not for the list. */
async function again(): Promise<void> {
  repairing.value = false;
  await run();
}

async function fix(act: () => Promise<void>): Promise<void> {
  if (repairing.value) return;
  repairing.value = true;
  note.value = checksText.repairing;
  try {
    await act();
    if (note.value === checksText.repairing) note.value = "";
  } catch (error) {
    note.value = explain(error).text;
  } finally {
    repairing.value = false;
  }
}

const stateOf = (index: number) =>
  index < passed.value.length ? "good" : index > passed.value.length ? "waiting" : failure.value ? "failed" : "running";
const said = computed(() => (running.value ? checksText.running : ready.value ? checksText.ready : ""));

defineExpose({ run });
onMounted(run);
</script>

<template>
  <ul class="preflight">
    <li v-for="(check, index) in CHECKS" :key="check" :data-state="stateOf(index)">
      <span class="mark" aria-hidden="true">
        <span v-if="stateOf(index) === 'running'" class="spinner"></span>
        <StateSign v-else-if="stateOf(index) === 'failed'" level="danger" />
        <template v-else>{{ checksText.mark[stateOf(index)] }}</template>
      </span>
      <div>
        <strong>{{ checksText.name(check, wanted, environment) }}</strong>
        <span class="visually-hidden"> : {{ checksText.state[stateOf(index)] }}</span>
        <p v-if="stateOf(index) === 'good'" class="detail">{{ checksText.passed(check, passed[index]!, wanted) }}</p>
        <div v-else-if="stateOf(index) === 'failed'">
          <div role="alert" class="reason">{{ failure!.text }}</div>
          <p v-if="failure!.detail"><TechnicalDetail :words="failure!.detail" /></p>
          <p v-if="repair">
            <a v-if="repair.to" class="btn" :href="repair.to">{{ repair.label }}</a>
            <BaseButton v-else :unavailable="repairing" @click="fix(repair.act!)">
              {{ repair.label }}<span v-if="repair.external" aria-hidden="true"> ↗</span>
            </BaseButton>
          </p>
        </div>
      </div>
    </li>
  </ul>
  <p role="status" class="detail">{{ note || said }}</p>
</template>
