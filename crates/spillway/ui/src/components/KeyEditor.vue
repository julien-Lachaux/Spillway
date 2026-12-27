<script setup lang="ts">
import { computed, nextTick, ref, useId } from "vue";

import { actions, defaultKeys, keysOf, refusal, type Action, type OwnAction } from "../keys";
import type { Screen } from "../route";
import { settingsText, text } from "../strings";
import BaseButton from "./BaseButton.vue";
import TextInput from "./TextInput.vue";

const props = defineProps<{
  chosen: Record<string, string>;
  save: (shortcuts: Record<string, string>) => Promise<void>;
}>();

const keys = computed(() => keysOf(props.chosen));
const changed = (action: Action) => keys.value[action] !== defaultKeys[action];
const id = useId();
/** The one row being changed, and what is typed in it. */
const editing = ref<Action | null>(null);
const typed = ref("");
/** The action whose key was refused, and why. */
const wrong = ref<{ action: Action; why: string } | null>(null);
const said = ref("");

const nameOf = (action: Action) =>
  action.startsWith("go:")
    ? text.goTo(text.sections[action.slice(3) as Screen])
    : text.actionName[action as OwnAction];

const element = (name: string) => document.getElementById(`${id}-${name}`);

async function edit(action: Action): Promise<void> {
  editing.value = action;
  typed.value = keys.value[action];
  wrong.value = null;
  said.value = "";
  await nextTick();
  element("field")?.focus();
}

/** Leaves the field, and gives the focus back to the button that opened it. */
async function close(action: Action): Promise<void> {
  editing.value = null;
  wrong.value = null;
  await nextTick();
  element(`edit-${action}`)?.focus();
}

async function store(shortcuts: Record<string, string>): Promise<boolean> {
  try {
    await props.save(shortcuts);
    return true;
  } catch {
    said.value = text.saveFailed;
    return false;
  }
}

/** Gives `key` to `action`, or says why it cannot have it. */
async function give(action: Action, key: string): Promise<boolean> {
  said.value = "";
  wrong.value = null;
  const refused = refusal(keys.value, action, key);
  if (refused) {
    const why = "taken" in refused ? text.keyTaken(key, nameOf(refused.taken)) : text.keyInvalid;
    wrong.value = { action, why };
    return false;
  }
  const all = { ...keys.value, [action]: key };
  // Only what differs from the defaults is kept.
  const chosen = Object.fromEntries(actions.filter((a) => all[a] && all[a] !== defaultKeys[a]).map((a) => [a, all[a]]));
  if (!(await store(chosen))) return false;
  said.value = text.keySaved(nameOf(action), key);
  return true;
}

async function submit(action: Action): Promise<void> {
  if (await give(action, typed.value.trim().toLowerCase())) await close(action);
  else {
    typed.value = keys.value[action];
    element("field")?.focus();
  }
}

async function restore(action: Action): Promise<void> {
  // The button leaves with the change it undoes.
  if (await give(action, defaultKeys[action])) element(`edit-${action}`)?.focus();
}

async function reset(): Promise<void> {
  said.value = "";
  wrong.value = null;
  editing.value = null;
  if (await store({})) {
    said.value = text.keysReset;
    await nextTick();
    element(`edit-${actions[0]}`)?.focus();
  }
}
</script>

<template>
  <p v-if="actions.some(changed)" class="actions">
    <BaseButton @click="reset">{{ text.resetKeys }}</BaseButton>
  </p>
  <div class="scroll" role="region" tabindex="0" :aria-label="text.shortcutsTable">
    <table>
      <caption class="visually-hidden">{{ text.shortcutsTable }}</caption>
      <thead>
        <tr>
          <th scope="col">{{ settingsText.action }}</th>
          <th scope="col">{{ settingsText.shortcut }}</th>
          <th scope="col"><span class="visually-hidden">{{ text.actionsColumn }}</span></th>
        </tr>
      </thead>
      <tbody>
        <tr v-for="action in actions" :key="action">
          <th scope="row">{{ nameOf(action) }}</th>
          <td>
            <span v-if="action.startsWith('go:')" class="prefix"><kbd>g</kbd> {{ text.then }}</span>
            <form v-if="editing === action" class="key-form" @submit.prevent="submit(action)" @keydown.esc.prevent.stop="close(action)">
              <TextInput
                :id="`${id}-field`"
                v-model="typed"
                class="key"
                maxlength="1"
                autocomplete="off"
                :aria-label="text.keyFor(nameOf(action))"
                :aria-invalid="wrong?.action === action ? true : undefined"
                :aria-describedby="wrong?.action === action ? `${id}-wrong` : undefined"
                @focus="($event.target as HTMLInputElement).select()"
              />
              <BaseButton type="submit" look="primary">{{ text.saveLimit }}</BaseButton>
              <BaseButton look="ghost" @click="close(action)">{{ text.cancel }}</BaseButton>
            </form>
            <template v-else>
              <kbd v-if="keys[action]">{{ keys[action] }}</kbd>
              <span v-else class="detail">{{ text.none_ }}</span>
              <span v-if="changed(action)" class="detail"> {{ settingsText.changed }}</span>
            </template>
            <span v-if="wrong?.action === action" :id="`${id}-wrong`" role="alert" class="detail error">{{ wrong.why }}</span>
          </td>
          <td class="row-actions">
            <template v-if="editing !== action">
              <BaseButton :id="`${id}-edit-${action}`" look="ghost" :name="settingsText.editName(nameOf(action))" @click="edit(action)">{{ settingsText.edit }}</BaseButton>
              <BaseButton v-if="changed(action)" look="ghost" :name="settingsText.restoreName(nameOf(action))" @click="restore(action)">{{ settingsText.restore }}</BaseButton>
            </template>
          </td>
        </tr>
        <tr v-for="[key, label] in settingsText.fixedKeys" :key="key">
          <th scope="row">{{ label }}</th>
          <td><kbd>{{ key }}</kbd> <span class="detail">{{ settingsText.fixed }}</span></td>
          <td></td>
        </tr>
      </tbody>
    </table>
  </div>
  <p role="status" class="detail">{{ said }}</p>
</template>
