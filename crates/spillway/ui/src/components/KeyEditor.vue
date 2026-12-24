<script setup lang="ts">
import { computed, ref, useId } from "vue";

import { actions, defaultKeys, keysOf, refusal, type Action, type OwnAction } from "../keys";
import type { Screen } from "../route";
import { text } from "../strings";

const props = defineProps<{
  chosen: Record<string, string>;
  save: (shortcuts: Record<string, string>) => Promise<void>;
}>();

const keys = computed(() => keysOf(props.chosen));
const id = useId();
/** The field whose key was refused, and why. */
const wrong = ref<{ action: Action; why: string } | null>(null);
const said = ref("");

const nameOf = (action: Action) =>
  action.startsWith("go:")
    ? text.goTo(text.sections[action.slice(3) as Screen])
    : text.actionName[action as OwnAction];

async function store(shortcuts: Record<string, string>): Promise<boolean> {
  try {
    await props.save(shortcuts);
    return true;
  } catch {
    said.value = text.saveFailed;
    return false;
  }
}

async function change(action: Action, event: Event): Promise<void> {
  const field = event.target as HTMLInputElement;
  const key = field.value.trim().toLowerCase();
  said.value = "";
  wrong.value = null;
  const refused = refusal(keys.value, action, key);
  if (refused) {
    const why = "taken" in refused ? text.keyTaken(key, nameOf(refused.taken)) : text.keyInvalid;
    wrong.value = { action, why };
    field.value = keys.value[action];
    return;
  }
  const all = { ...keys.value, [action]: key };
  // Only what differs from the defaults is kept.
  const chosen = Object.fromEntries(actions.filter((a) => all[a] && all[a] !== defaultKeys[a]).map((a) => [a, all[a]]));
  if (await store(chosen)) said.value = text.keySaved(nameOf(action), key);
  else field.value = keys.value[action];
}

async function reset(): Promise<void> {
  said.value = "";
  wrong.value = null;
  if (await store({})) said.value = text.keysReset;
}
</script>

<template>
  <div class="scroll" role="region" tabindex="0" :aria-label="text.shortcutsTable">
    <table>
      <caption class="visually-hidden">{{ text.shortcutsTable }}</caption>
      <thead>
        <tr><th v-for="column in text.shortcutColumns" :key="column" scope="col">{{ column }}</th></tr>
      </thead>
      <tbody>
        <tr v-for="action in actions" :key="action">
          <th scope="row">{{ nameOf(action) }}</th>
          <td>
            <span v-if="action.startsWith('go:')" class="prefix"><kbd>g</kbd> {{ text.then }}</span>
            <input
              class="key"
              type="text"
              maxlength="1"
              autocomplete="off"
              :value="keys[action]"
              :aria-label="text.keyFor(nameOf(action))"
              :aria-invalid="wrong?.action === action ? true : undefined"
              :aria-describedby="wrong?.action === action ? `${id}-wrong` : undefined"
              @focus="($event.target as HTMLInputElement).select()"
              @change="change(action, $event)"
            />
            <span v-if="wrong?.action === action" :id="`${id}-wrong`" role="alert" class="detail error">{{ wrong.why }}</span>
          </td>
        </tr>
      </tbody>
    </table>
  </div>
  <p class="detail">{{ text.paletteAlways }}</p>
  <p><button type="button" @click="reset">{{ text.resetKeys }}</button></p>
  <p role="status" class="detail">{{ said }}</p>
</template>
