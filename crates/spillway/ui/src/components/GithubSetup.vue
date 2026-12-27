<script setup lang="ts">
// The guided setup of the GitHub account: create the app, give its client id, link, install.
import { computed, nextTick, onMounted, onUnmounted, ref, useId, useTemplateRef, watch } from "vue";

import type { DataClient } from "../data/client";
import type { GithubAccess, GithubApp, GithubCode, GithubPage } from "../data/types";
import { explain } from "../failure";
import { setupTopic } from "../documentation/topics";
import { judge, pageOf, setupSteps, type InstallProblem, type SetupStep } from "../github-setup";
import { githubSetupText as words } from "../strings";
import GuidedEnd from "./GuidedEnd.vue";
import GuidedPicture from "./GuidedPicture.vue";
import GuidedStep, { type GuidedCopy, type GuidedState } from "./GuidedStep.vue";
import GuidedSteps from "./GuidedSteps.vue";

const props = defineProps<{
  client: DataClient;
  /** Where the setup stood. */
  app: GithubApp | null;
  login: string | null;
  access: GithubAccess[];
  /** The steps already checked: none to start over with another app. */
  done: SetupStep[];
}>();
const emit = defineEmits<{ quit: []; finish: [] }>();

/** While the app is being installed, GitHub is asked soon, then less and less often, up to this. */
const INSTALL_SECONDS = 5;
/** The page may stay open and forgotten: GitHub is not asked for ever. */
const INSTALL_MINUTES = 15;

const checked = ref(new Set<SetupStep>(props.done));
const first = setupSteps.findIndex((step) => !checked.value.has(step));
const at = ref(first < 0 ? setupSteps.length : first);
const step = computed<SetupStep | undefined>(() => setupSteps[at.value]);

const state = ref<GuidedState>("idle");
const status = ref("");
/** The words of the core about a failure. */
const detail = ref<string | null>(null);
/** The installation was waited for too long: it is asked again on demand. */
const stopped = ref(false);
const typed = ref(props.app?.client_id ?? "");
const code = ref<GithubCode | null>(null);
const login = ref(props.login);
const access = ref(props.access);
/** What the installation lacks: `null` once there is a good one. */
const problem = ref<InstallProblem | null>(judge(props.access));

const field = useTemplateRef("field");
const id = useId();

/** Changes with the step: an answer that comes after it is dropped. */
let turn = 0;
let timer: ReturnType<typeof setTimeout> | undefined;

const okText = computed<Record<SetupStep, string>>(() => ({
  app: words.steps.app.ok,
  client: words.steps.client.ok,
  link: words.steps.link.ok(login.value ?? ""),
  install: words.steps.install.ok(
    access.value.filter((one) => !one.suspended).reduce((sum, one) => sum + one.repositories, 0),
    access.value.some((one) => one.creates === true),
  ),
}));

function show(next: GuidedState, said = ""): void {
  state.value = next;
  stopped.value = false;
  status.value = said;
  detail.value = null;
}

function failed(error: unknown): void {
  const why = explain(error);
  show("failed", why.text);
  detail.value = why.detail;
}

function passed(one: SetupStep): void {
  checked.value.add(one);
  show("checked", okText.value[one]);
}

async function enter(): Promise<void> {
  turn++;
  clearTimeout(timer);
  const now = step.value;
  if (!now) return;
  if (checked.value.has(now)) return show("checked", okText.value[now]);
  show("idle");
  // The code is on the screen before the page that asks for it is opened.
  if (now === "link") await askCode();
  if (now === "install") await lookForInstallation();
}

/** The app may be installed already: from its page, or for another workstation. */
async function lookForInstallation(): Promise<void> {
  const mine = turn;
  try {
    const found = await props.client.githubAccess();
    // The page may have been opened meanwhile: the answer is then waited for.
    if (mine !== turn || state.value !== "idle") return;
    access.value = found;
    problem.value = judge(found);
    if (!problem.value) passed("install");
    else if (problem.value.kind !== "absent") show("failed", words.problem(problem.value));
  } catch (error) {
    if (mine === turn && state.value === "idle") failed(error);
  }
}

function go(to: number): void {
  if (step.value === "app" && to > at.value) checked.value.add("app");
  at.value = to;
}
watch(at, enter);
onMounted(enter);
onUnmounted(() => {
  turn++;
  clearTimeout(timer);
});

/** Opens a page of GitHub; `false` when it could not be. */
async function open(page: GithubPage): Promise<boolean> {
  const mine = turn;
  try {
    await props.client.openGithubPage(page);
    return mine === turn;
  } catch (error) {
    if (mine === turn) failed(error);
    return false;
  }
}

/** Asks again until `ask` answers `true`, on this step only; `seconds`: before the nth question. */
function wait(seconds: (nth: number) => number, ask: () => Promise<boolean>, nth = 1): void {
  const mine = turn;
  clearTimeout(timer);
  timer = setTimeout(async () => {
    try {
      const over = await ask();
      if (mine === turn && !over) wait(seconds, ask, nth + 1);
    } catch (error) {
      if (mine !== turn) return;
      code.value = null;
      failed(error);
    }
  }, seconds(nth) * 1000);
}

async function checkClient(): Promise<void> {
  if (state.value === "waiting") return;
  const given = typed.value.trim();
  const mine = turn;
  if (/^[\w.-]{1,100}$/.test(given)) {
    show("waiting", words.steps.client.waiting);
    try {
      const app = await props.client.checkGithubApp(given);
      if (mine !== turn) return;
      typed.value = app.client_id ?? given;
      return passed("client");
    } catch (error) {
      if (mine !== turn) return;
      failed(error);
    }
  } else {
    show("failed", given ? words.steps.client.malformed : words.steps.client.empty);
  }
  await nextTick();
  field.value?.focus();
}

async function askCode(): Promise<void> {
  const mine = turn;
  try {
    const started = await props.client.startGithubLink();
    if (mine === turn) code.value = started;
  } catch (error) {
    if (mine === turn) failed(error);
  }
}

async function link(): Promise<void> {
  const mine = turn;
  const again = state.value === "waiting";
  if (!code.value) await askCode();
  if (mine !== turn || !code.value) return;
  // The code stays on the screen when it cannot be copied.
  await navigator.clipboard?.writeText(code.value.code).catch(() => undefined);
  if (!(await open("device")) || again) return;
  show("waiting", words.steps.link.waiting);
  const { interval } = code.value;
  wait(() => interval, async () => {
    const account = await props.client.pollGithubLink();
    if (mine !== turn) return true;
    if (account === null) return false;
    login.value = account;
    passed("link");
    return true;
  });
}

async function install(): Promise<void> {
  const again = state.value === "waiting";
  if (!(await open(pageOf(problem.value ?? { kind: "absent" }))) || again) return;
  waitForInstallation();
}

function waitForInstallation(): void {
  const mine = turn;
  const seen = JSON.stringify(problem.value);
  const end = Date.now() + INSTALL_MINUTES * 60_000;
  show("waiting", words.steps.install.waiting);
  wait((nth) => Math.min(nth, INSTALL_SECONDS), async () => {
    const found = await props.client.githubAccess();
    if (mine !== turn) return true;
    access.value = found;
    problem.value = judge(found);
    if (!problem.value) passed("install");
    // What was wrong when the page was opened is being solved there.
    else if (JSON.stringify(problem.value) === seen) {
      if (Date.now() < end) return false;
      show("failed", words.steps.install.stopped(INSTALL_MINUTES));
      stopped.value = true;
    } else show("failed", words.problem(problem.value));
    return true;
  });
}

async function act(): Promise<void> {
  if (step.value === "app") {
    if (await open("new-app")) show("opened");
  } else if (step.value === "client") await checkClient();
  else if (step.value === "link") await link();
  else await install();
}

const copies = computed<GuidedCopy[]>(() =>
  step.value === "link" && code.value ? [{ value: code.value.code, code: true }] : [],
);
const action = computed(() => {
  if (step.value === "install") return words.steps.install.action[problem.value?.kind ?? "absent"];
  return words.steps[step.value ?? "app"].action as string;
});
const todo = computed<string[]>(() => {
  if (step.value === "app") return words.steps.app.todo;
  return step.value === "install" && (problem.value?.kind ?? "absent") === "absent" ? words.steps.install.todo : [];
});
</script>

<template>
  <GuidedSteps
    :client="client"
    :name="words.name"
    :topic="step && setupTopic[step]"
    :steps="setupSteps.map((one, index) => ({ id: one, label: words.steps[one].short, state: index === at ? 'current' : checked.has(one) ? 'checked' : 'todo' }))"
    @quit="step ? emit('quit') : emit('finish')"
  >
    <template #default="{ position }">
      <GuidedStep
        v-if="step"
        :key="step"
        :title="words.steps[step].title"
        :position="position"
        :say="words.steps[step].say"
        :copies="copies"
        :todo="todo"
        :action="action"
        :external="step !== 'client'"
        :manual="words.steps.app.manual"
        :state="state"
        :status="status"
        :detail="detail"
        :previous="at > 0"
        :check="stopped ? words.steps.install.check : undefined"
        @act="act"
        @next="go(at + 1)"
        @previous="go(at - 1)"
        @check="waitForInstallation"
      >
        <form v-if="step === 'client'" class="form" @submit.prevent="checkClient">
          <label :for="`${id}-client`">{{ words.clientId }}</label>
          <input
            :id="`${id}-client`"
            ref="field"
            v-model="typed"
            type="text"
            maxlength="100"
            autocomplete="off"
            spellcheck="false"
            :aria-invalid="state === 'failed'"
            :aria-describedby="`${id}-hint`"
          />
          <p :id="`${id}-hint`" class="detail">{{ words.clientHint }}</p>
        </form>
        <template #picture>
          <GuidedPicture v-if="step === 'app'" address="github.com/settings/apps/new" :caption="words.steps.app.picture">
            <div class="f">spillway-…</div>
            <i style="width: 80%"></i><i style="width: 55%"></i>
            <div class="hot">☑ Enable Device Flow</div>
            <i style="width: 70%"></i><i style="width: 40%"></i>
            <div class="hot">Create GitHub App</div>
          </GuidedPicture>
          <GuidedPicture v-else-if="step === 'client'" address="github.com/settings/apps/spillway-…" :caption="words.steps.client.picture">
            <div>App ID : 000000</div>
            <div class="hot">Client ID : Iv1.…</div>
            <i style="width: 75%"></i><i style="width: 50%"></i>
          </GuidedPicture>
          <GuidedPicture v-else-if="step === 'link'" address="github.com/login/device" :caption="words.steps.link.picture">
            <i style="width: 60%"></i>
            <div class="f">{{ code?.code ?? "····-····" }}</div>
            <div class="hot">Continue</div>
            <i style="width: 45%"></i>
            <div class="hot">Authorize spillway-…</div>
          </GuidedPicture>
          <GuidedPicture v-else address="github.com/settings/apps" :caption="words.steps.install.picture">
            <div class="hot">Edit</div>
            <div class="hot">Install App</div>
            <i style="width: 65%"></i>
            <div class="hot">◉ All repositories</div>
            <div class="f">○ Only select repositories</div>
            <div class="hot">Install</div>
          </GuidedPicture>
        </template>
      </GuidedStep>
      <GuidedEnd
        v-else
        :title="words.end"
        :checked="setupSteps.map((one) => ({ label: words.steps[one].short, text: okText[one] }))"
        @finish="emit('finish')"
      />
    </template>
  </GuidedSteps>
</template>
