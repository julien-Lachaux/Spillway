<script setup lang="ts">
// A project described with a brief, one step at a time: before its repository is created, or
// later by a pull request. No model is called: the operator carries the prompt and the answer.
import { computed, nextTick, onMounted, onUnmounted, reactive, ref, useId, useTemplateRef, watch } from "vue";

import { usePerform } from "../actions";
import BaseButton from "../components/BaseButton.vue";
import BaseCard from "../components/BaseCard.vue";
import BriefOutcome from "../components/BriefOutcome.vue";
import BriefPoints from "../components/BriefPoints.vue";
import DialogAction from "../components/DialogAction.vue";
import FailureNote from "../components/FailureNote.vue";
import FormField from "../components/FormField.vue";
import GuidedSteps from "../components/GuidedSteps.vue";
import LockedKey from "../components/LockedKey.vue";
import TechnicalDetail from "../components/TechnicalDetail.vue";
import type { DataClient } from "../data/client";
import type { BriefContent, BriefReading } from "../data/types";
import { explain, type Explained } from "../failure";
import { href, replace } from "../route";
import { briefProblem, briefText as say, guidedText, projectFormText, text } from "../strings";
import StateSign from "../components/StateSign.vue";
import TextInput from "../components/TextInput.vue";

const props = defineProps<{ client: DataClient; repository: string }>();
const emit = defineEmits<{ leave: [] }>();

const STEPS = ["idea", "prompt", "answer", "points", "agents"] as const;
type Step = (typeof STEPS)[number];
/** Without a word typed for that long, what is typed is kept. */
const KEEP_MS = 400;

/** `null`: not read yet. */
const reading = ref<BriefReading | null>(null);
/** What is typed; the reading is what the core drew from it last. */
const form = reactive<BriefContent>({ step: 1, copied: false, idea: "", answer: "", decisions: {} });
/** The answer whose check is shown. */
const checked = ref("");
/** Why the current step cannot be left, tied to its field. */
const refused = ref("");
/** Said once a text is on the clipboard, or could not be. */
const said = ref("");
/** The prompt is unfolded. */
const shown = ref(false);
const failure = ref<Explained | null>(null);
const busy = ref("");
const perform = usePerform();
const heading = useTemplateRef("heading");
const idea = useTemplateRef("idea");
const answer = useTemplateRef("answer");
const main = useTemplateRef("main");
const points = useTemplateRef("points");
const id = useId();

const creation = computed(() => reading.value?.creation ?? null);
/** Once a definition exists, there is only what it leaves open to decide. */
const steps = computed(() => (reading.value?.whole === false ? STEPS.slice(3) : [...STEPS]));
const step = computed<Step>(() => STEPS[form.step - 1]!);
const at = computed(() => steps.value.indexOf(step.value));
const rail = computed(() =>
  steps.value.map((one, index) => ({
    id: one,
    label: say.steps[one],
    state: index === at.value ? ("current" as const) : index < at.value ? ("checked" as const) : ("todo" as const),
  })),
);
/** The result of the check, while the answer is the one that was checked. */
const result = computed(() => (reading.value && checked.value !== "" && checked.value === form.answer ? reading.value : null));
/** The mistakes stay on screen while the next answer is pasted. */
const problems = computed(() => (checked.value !== "" ? (reading.value?.problems ?? []) : []));
const suspicious = computed(() => reading.value?.suspicious ?? []);

let timer: ReturnType<typeof setTimeout> | undefined;
let last: Promise<unknown> = Promise.resolve();
/** Keeps what is typed, one request after the other, and takes the reading of the newest. */
function save(): Promise<void> {
  clearTimeout(timer);
  timer = undefined;
  const content = structuredClone({ ...form, decisions: JSON.parse(JSON.stringify(form.decisions)) as BriefContent["decisions"] });
  const mine = last
    .catch(() => undefined)
    .then(() => props.client.saveBrief(props.repository, content))
    .then((read) => {
      // The mistakes of an answer stay until the next check.
      if (last !== mine) return;
      const kept = reading.value;
      reading.value =
        step.value === "answer" && kept && checked.value !== content.answer
          ? { ...read, problems: kept.problems, correction: kept.correction }
          : read;
    });
  last = mine;
  return mine;
}
watch(
  () => [form.idea, form.answer, form.decisions],
  () => {
    if (!reading.value) return;
    refused.value = "";
    clearTimeout(timer);
    timer = setTimeout(() => save().catch(fail), KEEP_MS);
  },
);
// Left by the history: the last words are kept too.
onUnmounted(() => {
  if (timer !== undefined) save().catch(() => undefined);
});

function fail(error: unknown): void {
  failure.value = explain(error);
}

/** Runs one thing at a time, and says why it failed. */
async function work(what: string, run: () => Promise<void>): Promise<void> {
  if (busy.value) return;
  busy.value = what;
  failure.value = null;
  try {
    await run();
  } catch (error) {
    fail(error);
  } finally {
    busy.value = "";
  }
}

async function go(to: Step): Promise<void> {
  form.step = STEPS.indexOf(to) + 1;
  refused.value = "";
  said.value = "";
  failure.value = null;
  await nextTick();
  heading.value?.focus();
  document.querySelector(".guided-scroll")?.scrollTo?.({ top: 0 });
}

const next = () =>
  work(say.keeping, async () => {
    if (step.value === "idea" && !form.idea.trim()) {
      refused.value = say.noIdea;
      idea.value?.focus();
      return;
    }
    await save();
    if (step.value === "idea" && suspicious.value.length) {
      idea.value?.focus();
      return;
    }
    if (step.value === "points" && !(await points.value?.check())) return;
    await go(STEPS[form.step]!);
    await save();
  });
const previous = () =>
  work(say.keeping, async () => {
    await go(STEPS[form.step - 2]!);
    await save();
  });

async function copy(value: string, done: string): Promise<boolean> {
  said.value = "";
  try {
    await navigator.clipboard.writeText(value);
    said.value = done;
    return true;
  } catch {
    said.value = say.copyFailed;
    return false;
  }
}
const copyPrompt = () =>
  work(say.keeping, async () => {
    // Refused by the system: the text is shown, to be copied by hand.
    shown.value = !(await copy(reading.value?.prompt ?? "", say.copied)) || shown.value;
    form.copied = true;
    await save();
    main.value?.focus();
  });

const check = () =>
  work(say.checking, async () => {
    if (!form.answer.trim()) {
      refused.value = say.noAnswerPasted;
      answer.value?.focus();
      return;
    }
    said.value = "";
    checked.value = form.answer;
    await save();
    // The button that goes on, or the one that copies the correction.
    await nextTick();
    main.value?.focus();
  });

/** Creates the repository, with what was described or without it. */
const create = (brief: boolean) =>
  work(projectFormText.creating, async () => {
    const wanted = creation.value;
    if (!wanted) return;
    await save();
    const [owner, name] = props.repository.split("/") as [string, string];
    const begun = await props.client.createProject({ environment: wanted.environment, name, owner, public: wanted.public, brief });
    replace(href("deployment", `${begun.environment}/${begun.repository}`));
  });

const propose = () =>
  work(say.proposing, async () => {
    await save();
    await perform(async () => {
      await props.client.proposeBrief(props.repository);
      emit("leave");
    }, say.proposed);
  });

/** A second try leaves even when nothing can be kept. */
let stuck = false;
function quit(): void {
  if (!reading.value) return emit("leave");
  void work(say.keeping, async () => {
    if (!stuck) {
      stuck = true;
      await save();
      stuck = false;
    }
    const kept = creation.value ? say.keptCreation(props.repository) : say.kept;
    await perform(
      async () => {
        if (creation.value) replace(href("projects"));
        else emit("leave");
      },
      stuck || !reading.value?.kept ? say.notKept : kept,
    );
  });
}

onMounted(() =>
  work(text.loading, async () => {
    const { step, copied, idea, answer, decisions, ...rest } = await props.client.openBrief(props.repository);
    Object.assign(form, { step, copied, idea, answer, decisions });
    checked.value = answer;
    reading.value = { step, copied, idea, answer, decisions, ...rest };
    await nextTick();
    heading.value?.focus();
  }),
);
</script>

<template>
  <GuidedSteps :client="client" :name="creation || !reading ? projectFormText.createTitle : say.complete" :subject="repository" :steps="rail" :past="say.past" @quit="quit">
    <template #default="{ position }">
      <div class="guided-step brief">
        <div>
          <h1 ref="heading" tabindex="-1"><span v-if="position && reading" class="visually-hidden">{{ position }} :</span> {{ reading ? say.titles[step] : say.opening }}</h1>

          <template v-if="!reading"></template>
          <form v-else-if="step === 'idea'" :id="`${id}-form`" class="form" @submit.prevent="next">
            <p class="say">{{ say.ideaLead }}</p>
            <FormField
              :label="say.idea"
              :hint="say.ideaHint(creation?.public === true)"
              :error="refused"
              :describedby="suspicious.length ? `${id}-secret` : undefined"
              v-slot="field"
            >
              <TextInput
                multiline
                v-bind="field"
                ref="idea"
                v-model="form.idea"
                rows="9"
                maxlength="60000"
                :aria-invalid="refused !== '' || suspicious.length > 0"
              />
            </FormField>
            <div role="status">
              <p v-if="suspicious.length" :id="`${id}-secret`" class="guided-status" data-state="failed">
                <StateSign level="warning" /> {{ say.suspicious(suspicious) }}
              </p>
            </div>
            <DialogAction>
              <template #back>
                <BaseButton v-if="at > 0" look="ghost" :unavailable="busy !== ''" @click="previous">{{ guidedText.previous }}</BaseButton>
                <span class="detail" aria-hidden="true">{{ position }}</span>
              </template>
              <BaseButton v-if="creation" large :unavailable="busy !== ''" :aria-describedby="`${id}-skip`" @click="create(false)">{{ say.skip }}</BaseButton>
              <BaseButton type="submit" :form="`${id}-form`" large look="primary" :unavailable="busy !== ''">{{ guidedText.next }}</BaseButton>
            </DialogAction>
            <p v-if="creation" :id="`${id}-skip`" class="detail">{{ say.skipDetail }}</p>
          </form>

          <template v-else-if="step === 'prompt'">
            <p class="say">{{ say.promptLead }}</p>
            <DialogAction>
              <template #back>
                <BaseButton v-if="at > 0" look="ghost" :unavailable="busy !== ''" @click="previous">{{ guidedText.previous }}</BaseButton>
                <span class="detail" aria-hidden="true">{{ position }}</span>
              </template>
              <BaseButton large :look="!form.copied ? 'primary' : undefined" :unavailable="busy !== ''" @click="copyPrompt">{{ form.copied ? say.copyAgain : say.copyPrompt }}</BaseButton>
              <BaseButton v-if="form.copied" ref="main" large look="primary" :unavailable="busy !== ''" @click="next">{{ say.haveAnswer }}</BaseButton>
            </DialogAction>
            <div role="status"><p v-if="said" class="guided-status">{{ said }}</p></div>
            <details :open="shown" @toggle="shown = ($event.target as HTMLDetailsElement).open">
              <summary>{{ say.seeCopied }}</summary>
              <pre class="brief-text" lang="en" tabindex="0" role="region" :aria-label="say.copiedName">{{ reading.prompt }}</pre>
            </details>
          </template>

          <form v-else-if="step === 'answer'" :id="`${id}-form`" class="form" @submit.prevent="result?.defined ? next() : check()">
            <p class="say">{{ say.answerLead }}</p>
            <BaseCard v-if="problems.length">
              <p role="alert" class="reason">{{ say.toCorrect(problems.length) }}</p>
              <ul :id="`${id}-problems`" class="brief-problems">
                <li v-for="(problem, index) in problems" :key="index">
                  <code>{{ problem.pointer || "/" }}</code> : {{ briefProblem(problem.code, problem.pointer) }}
                  <TechnicalDetail :words="problem.message" />
                </li>
              </ul>
              <p class="actions">
                <BaseButton ref="main" @click="copy(reading.correction ?? '', say.correctionCopied)">{{ say.copyCorrection }}</BaseButton>
              </p>
              <details>
                <summary>{{ say.seeCorrection }}</summary>
                <pre class="brief-text" lang="en" tabindex="0" role="region" :aria-label="say.correctionName">{{ reading.correction }}</pre>
              </details>
            </BaseCard>
            <FormField
              :label="problems.length ? say.newAnswer : say.steps.answer"
              :hint="say.answerHint"
              :error="refused"
              :describedby="problems.length ? `${id}-problems` : undefined"
              v-slot="field"
            >
              <TextInput
                multiline
                v-bind="field"
                ref="answer"
                v-model="form.answer"
                class="mono"
                rows="12"
                spellcheck="false"
                :aria-invalid="refused !== '' || (result !== null && !result.defined)"
              />
            </FormField>
            <DialogAction>
              <template #back>
                <BaseButton v-if="at > 0" look="ghost" :unavailable="busy !== ''" @click="previous">{{ guidedText.previous }}</BaseButton>
                <span class="detail" aria-hidden="true">{{ position }}</span>
              </template>
              <BaseButton v-if="result?.defined" ref="main" type="submit" :form="`${id}-form`" large look="primary" :unavailable="busy !== ''">{{ guidedText.next }}</BaseButton>
              <BaseButton v-else type="submit" :form="`${id}-form`" large look="primary" :unavailable="busy !== ''">{{ say.check }}</BaseButton>
            </DialogAction>
            <div role="status">
              <p v-if="result?.defined" class="guided-status" data-state="checked"><span class="ok" aria-hidden="true">✓</span> {{ say.valid(result.points.length) }}</p>
              <p v-else-if="said" class="guided-status">{{ said }}</p>
            </div>
          </form>

          <form v-else-if="step === 'points'" :id="`${id}-form`" @submit.prevent="next">
            <p class="say">{{ reading.points.length ? say.pointsLead : say.noPoint }}</p>
            <BriefPoints ref="points" v-model="form.decisions" :points="reading.points" :refused="reading.refused" />
            <DialogAction>
              <template #back>
                <BaseButton v-if="at > 0" look="ghost" :unavailable="busy !== ''" @click="previous">{{ guidedText.previous }}</BaseButton>
                <span class="detail" aria-hidden="true">{{ position }}</span>
              </template>
              <BaseButton type="submit" :form="`${id}-form`" large look="primary" :unavailable="busy !== ''">{{ guidedText.next }}</BaseButton>
            </DialogAction>
          </form>

          <template v-else>
            <BriefOutcome :reading="reading" />
            <DialogAction>
              <template #back>
                <BaseButton v-if="at > 0" look="ghost" :unavailable="busy !== ''" @click="previous">{{ guidedText.previous }}</BaseButton>
                <span class="detail" aria-hidden="true">{{ position }}</span>
              </template>
              <BaseButton large look="primary" :unavailable="busy !== ''" @click="creation ? create(true) : propose()">{{ creation ? projectFormText.create : say.propose }}</BaseButton>
            </DialogAction>
          </template>

          <p v-if="busy" role="status" class="detail">{{ busy }}</p>
          <p v-if="failure"><FailureNote :failure="failure" /></p>
          <!-- Only the pull request pushes: a creation asks for it on the screen of its deployment. -->
          <LockedKey :client="client" :failure="failure" @opened="propose" />
        </div>
      </div>
    </template>
  </GuidedSteps>
</template>
