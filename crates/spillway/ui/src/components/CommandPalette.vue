<script setup lang="ts">
import { DialogContent, DialogOverlay, DialogPortal, DialogRoot, DialogTitle } from "reka-ui";
import { computed, nextTick, ref, useId, watch } from "vue";

import { text } from "../strings";
import TextInput from "./TextInput.vue";

export interface Entry {
  label: string;
  /** The category it is listed under: the entries of one follow each other. */
  category: string;
  href: string;
  /** The keys that do the same. */
  keys?: string;
}

const props = defineProps<{ entries: Entry[] }>();
const open = defineModel<boolean>("open", { required: true });

const query = ref("");
const active = ref(0);
const list = useId();
const option = (index: number) => `${list}-${index}`;
/** Without case nor accents. */
const plain = (value: string) => value.normalize("NFD").replace(/\p{Mn}/gu, "").toLowerCase();
const found = computed(() => {
  const wanted = plain(query.value).split(/\s+/);
  // Each word is looked for: the name of a category finds all that is under it.
  return props.entries.filter((e) => {
    const said = plain(`${e.category} ${e.label}`);
    return wanted.every((word) => said.includes(word));
  });
});
/** What is found, by category; each entry keeps its place in the whole list, for the arrows. */
const categories = computed(() => {
  const all: { name: string; entries: { entry: Entry; index: number }[] }[] = [];
  found.value.forEach((entry, index) => {
    if (all.at(-1)?.name !== entry.category) all.push({ name: entry.category, entries: [] });
    all.at(-1)!.entries.push({ entry, index });
  });
  return all;
});
/** Set when the palette navigates: the new screen then takes the focus. */
let going = false;

watch(open, (value) => {
  if (!value) return;
  query.value = "";
  active.value = 0;
  going = false;
});
watch(query, () => (active.value = 0));

async function move(step: number): Promise<void> {
  const count = found.value.length;
  if (!count) return;
  active.value = (active.value + step + count) % count;
  await nextTick();
  document.getElementById(option(active.value))?.scrollIntoView?.({ block: "nearest" });
}

function run(entry: Entry | undefined): void {
  if (!entry) return;
  going = location.hash !== entry.href;
  location.hash = entry.href;
  open.value = false;
}

function closed(event: Event): void {
  if (going) event.preventDefault();
}
</script>

<template>
  <DialogRoot v-model:open="open">
    <DialogPortal>
      <DialogOverlay class="overlay" />
      <DialogContent class="dialog palette" :aria-describedby="undefined" @close-auto-focus="closed">
        <DialogTitle class="visually-hidden">{{ text.palette }}</DialogTitle>
        <TextInput
          v-model="query"
          role="combobox"
          aria-autocomplete="list"
          aria-expanded="true"
          autocomplete="off"
          :aria-label="text.paletteSearch"
          :placeholder="text.paletteSearch"
          :aria-controls="list"
          :aria-activedescendant="found.length ? option(active) : undefined"
          @keydown.down.prevent="move(1)"
          @keydown.up.prevent="move(-1)"
          @keydown.enter.prevent="run(found[active])"
        />
        <!-- Scrolls with the arrows of the field, which keeps the focus. -->
        <div :id="list" role="listbox" tabindex="-1" :aria-label="text.paletteResults">
          <div v-for="(category, at) in categories" :key="category.name" role="group" :aria-labelledby="`${list}-category-${at}`">
            <span :id="`${list}-category-${at}`" class="category">{{ category.name }}</span>
            <ul role="presentation">
              <li
                v-for="{ entry, index } in category.entries"
                :id="option(index)"
                :key="`${entry.href} ${entry.label}`"
                role="option"
                :aria-selected="index === active"
                @mousemove="active = index"
                @click="run(entry)"
              >
                <span>{{ entry.label }}</span>
                <kbd v-if="entry.keys" aria-hidden="true">{{ entry.keys }}</kbd>
              </li>
            </ul>
          </div>
        </div>
        <p role="status" class="detail">{{ text.results(found.length) }}</p>
      </DialogContent>
    </DialogPortal>
  </DialogRoot>
</template>
