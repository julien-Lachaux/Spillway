<script setup lang="ts">
// The group is part of the identifier of a project: it changes on every environment, or on none.
import {
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogOverlay,
  DialogPortal,
  DialogRoot,
  DialogTitle,
  DialogTrigger,
} from "reka-ui";
import { computed, ref, useId, watch } from "vue";

import { usePerform } from "../actions";
import type { DataClient } from "../data/client";
import type { Orchestrator } from "../data/types";
import { explain, type Explained } from "../failure";
import { managedName, shortName, type Project } from "../model";
import { href, replace } from "../route";
import { regroupText as words, text } from "../strings";
import BaseButton from "./BaseButton.vue";
import FailureNote from "./FailureNote.vue";
import FormField from "./FormField.vue";
import SelectBox from "./SelectBox.vue";

const props = defineProps<{ client: DataClient; project: Project; groups: string[]; orchestrators: Orchestrator[] }>();

const id = useId();
const perform = usePerform();
const open = ref(false);
/** Empty: no group. */
const chosen = ref("");
const busy = ref(false);
const failure = ref<Explained | null>(null);
watch(open, () => {
  chosen.value = props.project.group ?? "";
  failure.value = null;
});

const options = computed(() => [
  { value: "", label: words.none },
  ...props.groups.map((group) => ({ value: group, label: group })),
]);
/** What the core would refuse, said before it is asked. */
const refused = computed(() => {
  const { clones, workspaces, id: name } = props.project;
  if (clones.length === 0) return words.noClone;
  if (workspaces.length) return words.workspaces(workspaces.length, name);
  const managing = props.orchestrators.find((o) => managedName(o, name));
  if (managing) return words.managed(managing.environment === "local" ? text.workstation : text.serviceOn(managing.environment));
  const silent = clones.filter((c) => c.environment.status !== "ok").map((c) => c.environment.name);
  return silent.length ? words.silent(silent.join(", ")) : null;
});
const ready = computed(() => !refused.value && !busy.value && chosen.value !== (props.project.group ?? ""));

async function apply(): Promise<void> {
  if (!ready.value) return;
  busy.value = true;
  failure.value = null;
  const group = chosen.value || null;
  const name = shortName(props.project.id);
  try {
    await perform(async () => {
      await props.client.regroupProject(props.project.id, group);
      // The page of the old identifier is gone.
      replace(href("projects", group === null ? name : `${group}/${name}`));
    }, words.done);
  } catch (error) {
    failure.value = explain(error);
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <DialogRoot v-model:open="open">
    <DialogTrigger as-child><BaseButton look="ghost" :name="words.changeName">{{ words.change }}</BaseButton></DialogTrigger>
    <DialogPortal>
      <DialogOverlay class="overlay" />
      <DialogContent class="dialog">
        <DialogTitle>{{ words.title(project.id) }}</DialogTitle>
        <DialogDescription>{{ words.about }}</DialogDescription>
        <form class="form" @submit.prevent="apply">
          <FormField :label="text.group" v-slot="field">
            <SelectBox v-bind="field" v-model="chosen" :options="options" />
          </FormField>
          <p v-if="refused" :id="`${id}-why`" class="reason">{{ refused }}</p>
          <p v-if="failure"><FailureNote :failure="failure" /></p>
          <p class="dialog-actions">
            <DialogClose as-child><BaseButton>{{ text.cancel }}</BaseButton></DialogClose>
            <BaseButton type="submit" look="primary" :unavailable="!ready" :aria-describedby="refused ? `${id}-why` : undefined">{{ words.apply }}</BaseButton>
          </p>
        </form>
      </DialogContent>
    </DialogPortal>
  </DialogRoot>
</template>
