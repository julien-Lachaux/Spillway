<script setup lang="ts">
// Creates a group, or changes its description and its shared context, on every environment.
import { computed, reactive, ref, useId } from "vue";

import { usePerform } from "../actions";
import BaseButton from "../components/BaseButton.vue";
import TechnicalDetail from "../components/TechnicalDetail.vue";
import type { DataClient } from "../data/client";
import type { GroupSaved, GroupValue, KnownGroup } from "../data/types";
import { CommandFailure, explain, type Explained } from "../failure";
import { agreed, isGroupName, isRepository, repositoryName, type Project } from "../model";
import { href } from "../route";
import { groupText } from "../strings";

const props = defineProps<{
  client: DataClient;
  /** `null`: a new one. */
  group: KnownGroup | null;
  groups: KnownGroup[];
  projects: Project[];
}>();

/** The name once the group exists, which a creation refused by one environment may have done. */
const made = ref(props.group?.name ?? null);
const form = reactive({ name: "", description: "", context: "" });
function fill(value: GroupValue): void {
  form.description = value.description;
  form.context = value.context ? repositoryName(value.context) : "";
}
const current = props.group && agreed(props.group);
if (current) fill(current);
/** The values to choose from when the environments differ: none is proposed. */
const versions = props.group && props.group.values.length > 1 ? props.group.values : [];
const chosen = ref<number | null>(null);
function choose(index: number): void {
  chosen.value = index;
  fill(versions[index]!);
}
const undecided = computed(() => versions.length > 0 && chosen.value === null);
const taken = computed(
  () =>
    made.value === null &&
    (props.groups.some((g) => g.name === form.name) || props.projects.some((p) => p.id === form.name)),
);
const wrongContext = computed(() => form.context.trim() !== "" && !isRepository(form.context.trim()));
/** What is left to read once saved: refusals, and keys to delete. */
const saved = ref<GroupSaved[]>([]);
const refusals = computed(() => saved.value.filter((s) => s.error));
const removedKeys = computed(() => saved.value.flatMap((s) => (s.removed_key ? [{ ...s, key: s.removed_key }] : [])));
const id = useId();
const busy = ref(false);
const failure = ref<Explained | null>(null);
const perform = usePerform();

function reason({ code, message }: NonNullable<GroupSaved["error"]>): string {
  return groupText.reasons[code] ?? explain(new CommandFailure(code, message)).text;
}

async function submit(): Promise<void> {
  const name = made.value ?? form.name;
  if (busy.value || !isGroupName(name, made.value !== null) || taken.value || wrongContext.value) return;
  if (undecided.value) {
    failure.value = { text: groupText.chooseFirst, detail: null };
    return;
  }
  busy.value = true;
  failure.value = null;
  saved.value = [];
  try {
    let refused = false;
    await perform(async () => {
      const done = await props.client.saveGroup({
        name,
        description: form.description.trim(),
        context: form.context.trim() || null,
        create: made.value === null,
      });
      made.value = name;
      saved.value = done;
      // An environment that does not answer is shown as behind on the page of the group.
      refused = done.some((s) => s.error && s.error.code !== "unreachable");
      if (refused) throw new Error(groupText.refused);
    }, groupText.saved(name));
    // A key to delete is said nowhere else.
    if (removedKeys.value.length === 0) location.hash = href("groups", name);
  } catch (error) {
    failure.value = explain(error);
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <form class="form" @submit.prevent="submit">
    <p class="detail">{{ groupText.lead }}</p>
    <p v-if="made !== null" class="detail">{{ groupText.nameFixed(made) }}</p>
    <template v-else>
      <label :for="`${id}-name`">{{ groupText.name }}</label>
      <input
        :id="`${id}-name`"
        v-model="form.name"
        type="text"
        required
        maxlength="100"
        pattern="[a-z0-9][a-z0-9\-]*"
        autocomplete="off"
        spellcheck="false"
        :placeholder="groupText.namePlaceholder"
        :aria-invalid="taken || undefined"
        :aria-describedby="`${id}-name-hint ${id}-name-error`"
      />
      <p :id="`${id}-name-hint`" class="detail">{{ groupText.nameHint }}</p>
      <p :id="`${id}-name-error`" role="status" class="reason">{{ taken ? groupText.nameTaken : "" }}</p>
    </template>

    <fieldset v-if="versions.length" class="choices">
      <legend>{{ groupText.chooseLegend }}</legend>
      <label v-for="(one, index) in versions" :key="index" class="choice">
        <input type="radio" :name="`${id}-version`" required :checked="chosen === index" @change="choose(index)" />
        <span>
          <strong>{{ one.description || groupText.noDescription }}</strong>
          <span class="detail">
            <code v-if="one.context">{{ repositoryName(one.context) }}</code>
            <template v-else>{{ groupText.withoutContext }}</template>.
            {{ groupText.heldBy(one.environments) }}
          </span>
        </span>
      </label>
    </fieldset>

    <label :for="`${id}-description`">{{ groupText.description }}</label>
    <input :id="`${id}-description`" v-model="form.description" type="text" maxlength="500" autocomplete="off" :aria-describedby="`${id}-description-hint`" />
    <p :id="`${id}-description-hint`" class="detail">{{ groupText.descriptionHint }}</p>

    <label :for="`${id}-context`">{{ groupText.contextField }}</label>
    <input
      :id="`${id}-context`"
      v-model="form.context"
      type="text"
      maxlength="210"
      autocomplete="off"
      spellcheck="false"
      :placeholder="groupText.contextPlaceholder"
      :aria-invalid="wrongContext || undefined"
      :aria-describedby="`${id}-context-hint ${id}-context-error`"
    />
    <p :id="`${id}-context-hint`" class="detail">{{ groupText.contextHint }}</p>
    <p :id="`${id}-context-error`" role="status" class="reason">{{ wrongContext ? groupText.contextFormat : "" }}</p>

    <p><BaseButton type="submit" look="primary" :unavailable="busy || taken || wrongContext || undecided">{{ made === null ? groupText.submitNew : groupText.submit }}</BaseButton></p>
    <p role="status" class="detail">{{ busy ? groupText.saving : "" }}</p>
    <div v-if="failure" role="alert" class="reason">
      <p>{{ failure.text }} <TechnicalDetail v-if="failure.detail" :words="failure.detail" /></p>
      <ul v-if="refusals.length">
        <li v-for="one in refusals" :key="one.environment">{{ one.environment }} : {{ reason(one.error!) }}</li>
      </ul>
    </div>
    <div v-if="removedKeys.length" role="status">
      <p>{{ groupText.removeKeys }}</p>
      <ul>
        <li v-for="one in removedKeys" :key="one.environment">{{ one.environment }} : <code>{{ one.key }}</code></li>
      </ul>
      <p v-if="!failure"><a class="inline" :href="href('groups', made!)">{{ groupText.openGroup }}</a></p>
    </div>
  </form>
</template>
