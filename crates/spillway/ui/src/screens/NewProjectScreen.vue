<script setup lang="ts">
// The form of a new project, inside its dialog: what, where, then the checks. A new repository is
// then described, and created only at the end of its brief.
import { computed, nextTick, onMounted, reactive, ref, useId, useTemplateRef, watch } from "vue";

import BaseBanner from "../components/BaseBanner.vue";
import BaseButton from "../components/BaseButton.vue";
import ChoiceCard from "../components/ChoiceCard.vue";
import DialogAction from "../components/DialogAction.vue";
import FailureNote from "../components/FailureNote.vue";
import FormField from "../components/FormField.vue";
import GithubRepositoryPicker from "../components/GithubRepositoryPicker.vue";
import ProjectChecks from "../components/ProjectChecks.vue";
import SelectBox from "../components/SelectBox.vue";
import TextInput from "../components/TextInput.vue";
import WorkstationKey, { type KeyTask } from "../components/WorkstationKey.vue";
import type { DataClient } from "../data/client";
import type { EnvironmentSnapshot, Owner, Wanted } from "../data/types";
import { explain, type Explained } from "../failure";
import { hasRole } from "../model";
import { href, replace } from "../route";
import { briefText, projectFormText as say, text } from "../strings";

const props = defineProps<{
  client: DataClient;
  environments: EnvironmentSnapshot[];
  /** `owner/repo` to deploy, chosen on the page of its project; `existing`: not chosen yet. */
  repository: string | null;
}>();

type Step = "what" | "where" | "checks";

const creates = props.repository === null;
const given = props.repository?.includes("/") ? props.repository : "";
const step = ref<Step>(given ? "where" : "what");
/** `undefined`: not known yet. */
const login = ref<string | null | undefined>(undefined);
const owners = ref<Owner[]>([]);
const form = reactive({
  name: "",
  owner: "",
  repository: given,
  visibility: "private" as "private" | "public",
  environment: "",
});
/** Why the current step cannot be left, tied to its field. */
const refused = ref("");
const failure = ref<Explained | null>(null);
const busy = ref(false);
const ready = ref(false);
const running = ref(false);
/** What to do with the key of the workstation, before the checks go on. */
const key = ref<{ task: KeyTask; file: string | null } | null>(null);
const heading = useTemplateRef("heading");
const nameField = useTemplateRef("nameField");
const checks = useTemplateRef("checks");
const id = useId();

const places = computed(() =>
  props.environments
    .filter((e): e is EnvironmentSnapshot & { name: string } => e.name !== null && hasRole(e, "dev"))
    .map((e) => {
      const used = e.workspaces?.length ?? null;
      const limit = e.info?.limits.max_workspaces ?? null;
      const known = used !== null && limit !== null;
      const blocked =
        e.status !== "ok" ? say.silent : known && used >= limit ? say.full(used, limit) : null;
      return { name: e.name, blocked, about: blocked ?? (known ? say.slots(used, limit) : "") };
    }),
);
// The first that can take it, until another is chosen. The environments are read again while the
// form is filled: the one shown, then checked, is never replaced by another.
watch(places, (all) => (form.environment ||= all.find((p) => !p.blocked)?.name ?? ""), { immediate: true });
/** The one shown can no longer take the project. */
const gone = computed(
  () => form.environment !== "" && !places.value.some((p) => p.name === form.environment && !p.blocked),
);
watch(form, () => (refused.value = ""));

const wanted = computed<Wanted>(() =>
  creates ? { name: form.name, ...(form.owner ? { owner: form.owner } : {}) } : { repository: form.repository.trim() },
);

async function go(to: Step): Promise<void> {
  step.value = to;
  key.value = null;
  refused.value = "";
  failure.value = null;
  ready.value = false;
  // Checks that are left can no longer say that they ended.
  running.value = false;
  await nextTick();
  heading.value?.focus();
}

function next(): void {
  if (step.value === "what") {
    if (creates && !/^[a-z0-9][a-z0-9-]*$/.test(form.name)) {
      refused.value = say.badName;
      nameField.value?.focus();
    } else if (!creates && !/^[\w.-]+\/[\w.-]+$/.test(form.repository.trim())) refused.value = say.noRepository;
    else void go("where");
  } else if (step.value === "where") {
    if (!form.environment) refused.value = say.noEnvironment;
    else if (!gone.value) void go("checks");
  }
}

async function start(): Promise<void> {
  if (busy.value || !ready.value || gone.value) return;
  busy.value = true;
  failure.value = null;
  try {
    if (creates) {
      const repository = `${form.owner || login.value}/${form.name}`;
      await props.client.startBrief(repository, form.environment, form.visibility === "public");
      // In place of the form: going back from the brief leads to where the form was opened.
      replace(href("brief", repository));
      return;
    }
    const begun = await props.client.deployProject(form.environment, form.repository.trim());
    location.hash = href("deployment", `${begun.environment}/${begun.repository}`);
  } catch (error) {
    failure.value = explain(error);
  } finally {
    busy.value = false;
  }
}

onMounted(async () => {
  try {
    login.value = await props.client.githubStatus();
    if (creates && login.value !== null) {
      owners.value = await props.client.githubOwners();
      form.owner = owners.value[0]?.account ?? "";
    }
  } catch (error) {
    failure.value = explain(error);
    login.value ??= null;
  }
});
</script>

<template>
  <p v-if="login === undefined" role="status">{{ text.githubChecking }}</p>
  <template v-else-if="login === null">
    <BaseBanner severity="warning">
      <p><strong>{{ say.accountTitle }}</strong> {{ say.accountDetail }}</p>
    </BaseBanner>
    <DialogAction><a class="btn primary" :href="href('link-github')">{{ text.linkGithub }}</a></DialogAction>
  </template>

  <WorkstationKey v-else-if="key" :client="client" :task="key.task" :file="key.file" @back="go('checks')" @done="go('checks')" />

  <form v-else :id="`${id}-form`" class="form" @submit.prevent="step === 'checks' ? start() : next()">
    <p v-if="step !== 'checks'" class="detail">{{ creates ? say.createLead : say.linkLead }}</p>
    <h2 :id="`${id}-step`" ref="heading" tabindex="-1">{{ creates || step !== "what" ? say.step[step] : say.chooseRepository }}</h2>

    <template v-if="step === 'what' && creates">
      <FormField :label="say.name" :hint="say.nameHint" :error="refused" v-slot="field">
        <TextInput
          v-bind="field"
          ref="nameField"
          v-model.trim="form.name"
          maxlength="100"
          autocomplete="off"
          spellcheck="false"
        />
      </FormField>

      <FormField :label="say.owner" v-slot="field">
        <SelectBox
          v-bind="field"
          v-model="form.owner"
          :options="owners.map((o) => ({ value: o.account, label: say.ownerOption(o.account, o.organization) }))"
        />
      </FormField>

      <fieldset class="choices">
        <legend>{{ text.visibility }}</legend>
        <ChoiceCard
          v-for="kind in (['private', 'public'] as const)"
          :key="kind"
          v-model="form.visibility"
          :name="`${id}-visibility`"
          :value="kind"
        >
          <strong>{{ say.visibility[kind].name }}</strong>
          <span class="detail">{{ say.visibility[kind].about }}</span>
        </ChoiceCard>
      </fieldset>
      <BaseBanner v-if="form.visibility === 'public'" severity="warning">
        <p>{{ say.publicWarning }}</p>
      </BaseBanner>
    </template>

    <template v-else-if="step === 'what'">
      <GithubRepositoryPicker v-model="form.repository" :client="client" />
      <p v-if="refused" role="alert" class="reason">{{ refused }}</p>
    </template>

    <template v-else-if="step === 'where'">
      <p v-if="!creates" class="detail"><code>{{ form.repository }}</code></p>
      <fieldset class="choices" :aria-labelledby="`${id}-step`">
        <ChoiceCard
          v-for="place in places"
          :key="place.name"
          v-model="form.environment"
          :name="`${id}-environment`"
          :value="place.name"
          :disabled="place.blocked !== null"
        >
          <strong>{{ place.name }}</strong>
          <span class="detail">{{ place.about }}</span>
        </ChoiceCard>
      </fieldset>
      <p v-if="places.length === 0" class="detail">{{ text.noTarget }}</p>
      <p v-if="refused" role="alert" class="reason">{{ refused }}</p>
    </template>

    <template v-else>
      <p class="detail">{{ creates ? say.nothingYet : say.nothingYetExisting }}</p>
      <ProjectChecks ref="checks" v-model:ready="ready" v-model:running="running" :client="client" :environment="form.environment" :wanted="wanted" @key="(task, file) => (key = { task, file })" />
    </template>

    <p v-if="gone && step !== 'what' && !busy" :id="`${id}-gone`" role="alert" class="reason">{{ say.environmentGone(form.environment) }}</p>
    <p v-if="busy" role="status">{{ creates ? briefText.keeping : say.starting }}</p>
    <DialogAction>
      <template #back>
        <BaseButton v-if="step === 'where'" @click="go('what')">{{ say.back }}</BaseButton>
        <BaseButton v-if="step === 'checks'" :unavailable="busy" @click="busy || go('where')">{{ say.back }}</BaseButton>
      </template>
      <BaseButton v-if="step !== 'checks'" type="submit" :form="`${id}-form`" look="primary" :aria-describedby="gone && step === 'where' ? `${id}-gone` : undefined">{{ say.next }}</BaseButton>
      <template v-else>
        <BaseButton v-if="!ready" look="primary" :unavailable="running" @click="checks?.run()">{{ say.again }}</BaseButton>
        <BaseButton v-else type="submit" :form="`${id}-form`" look="primary" :unavailable="busy || gone" :aria-describedby="gone && !busy ? `${id}-gone` : undefined">{{ creates ? briefText.describe : say.deploy }}</BaseButton>
      </template>
    </DialogAction>
  </form>
  <p v-if="failure"><FailureNote :failure="failure" /></p>
</template>
