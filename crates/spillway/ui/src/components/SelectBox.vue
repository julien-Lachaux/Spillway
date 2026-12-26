<script setup lang="ts" generic="T extends string | number">
import { computed, nextTick, onBeforeUnmount, ref, useId, useTemplateRef, watch } from "vue";

/*
 * A drop-down that opens over its field, the chosen option in the field's place.
 * The WAI-ARIA "select-only combobox": the focus stays on the field. Not Reka's Select: its
 * item-aligned viewport injects a <style> element, which the desktop shell's CSP refuses, and it
 * accepts no empty value.
 * Positions are set through the CSSOM only, for the same reason.
 */
export interface SelectOption<V> {
  value: V;
  label: string;
  disabled?: boolean;
}

defineOptions({ inheritAttrs: false });
const props = defineProps<{ modelValue: T; options: SelectOption<T>[] }>();
const emit = defineEmits<{ "update:modelValue": [value: T] }>();

/** Between the list and the edges of the window. */
const MARGIN = 8;
const MAX_HEIGHT = 288;
/** A pause longer than this starts a new search by letters. */
const SEARCH_MS = 500;
/** Without it, the `popover` attribute would hide the list for good. */
const topLayer = "showPopover" in HTMLElement.prototype;

const field = useTemplateRef("field");
const list = useTemplateRef("list");
const id = useId();
const open = ref(false);
const active = ref(-1);
const name = ref<string>();
const chosen = computed(() => props.options.findIndex((o) => o.value === props.modelValue));
const optionId = (index: number) => `${id}-${index}`;

function choose(index: number): void {
  const option = props.options[index];
  if (option && !option.disabled && option.value !== props.modelValue) {
    emit("update:modelValue", option.value);
  }
}

/** The first option that can be chosen from `from` on, in the direction of `step`. */
function enabled(from: number, step: 1 | -1): number {
  for (let i = from; i >= 0 && i < props.options.length; i += step) {
    if (!props.options[i]!.disabled) return i;
  }
  return -1;
}

/** Where an arrow, Home or End leads from `from`; `undefined` for another key. */
function moved(key: string, from: number): number | undefined {
  const last = props.options.length - 1;
  let to: number;
  if (key === "ArrowDown") to = enabled(from + 1, 1);
  else if (key === "ArrowUp") to = enabled(from < 0 ? last : from - 1, -1);
  else if (key === "Home") to = enabled(0, 1);
  else if (key === "End") to = enabled(last, -1);
  else return undefined;
  return to < 0 ? from : to;
}

let typed = "";
let typedAt = 0;

/** The option that the letters typed so far lead to, or -1. */
function found(event: KeyboardEvent, from: number): number {
  if (event.timeStamp - typedAt > SEARCH_MS) typed = "";
  typedAt = event.timeStamp;
  typed += event.key.toLocaleLowerCase();
  // The same letter again goes to the next option that starts with it.
  const repeated = [...typed].every((letter) => letter === typed[0]);
  const wanted = repeated ? typed[0]! : typed;
  const count = props.options.length;
  const start = repeated ? from + 1 : Math.max(from, 0);
  for (let step = 0; step < count; step++) {
    const index = (start + step) % count;
    const option = props.options[index]!;
    if (!option.disabled && option.label.trim().toLocaleLowerCase().startsWith(wanted)) return index;
  }
  return -1;
}

/** Covers the field with the chosen option, as far as the window allows. */
function place(): void {
  const box = field.value;
  const popup = list.value;
  if (!box || !popup) return;
  const at = box.getBoundingClientRect();
  const width = document.documentElement.clientWidth || window.innerWidth;
  const height = document.documentElement.clientHeight || window.innerHeight;
  popup.style.setProperty("--select-row", `${at.height}px`);
  popup.style.minWidth = `${at.width}px`;
  popup.style.maxHeight = `${Math.min(MAX_HEIGHT, height - 2 * MARGIN)}px`;
  const option = popup.children[Math.max(chosen.value, 0)] as HTMLElement | undefined;
  if (option && popup.scrollHeight > popup.clientHeight) {
    popup.scrollTop = Math.max(0, option.offsetTop - (popup.clientHeight - option.offsetHeight) / 2);
  }
  const offset = option ? option.offsetTop + popup.clientTop - popup.scrollTop : 0;
  const clamp = (value: number, max: number) => Math.max(MARGIN, Math.min(value, max - MARGIN));
  popup.style.left = `${clamp(at.left, width - popup.offsetWidth)}px`;
  popup.style.top = `${clamp(at.top - offset, height - popup.offsetHeight)}px`;
}

/** Scrolls the list alone: `scrollIntoView` would move the page too. */
function reveal(): void {
  const popup = list.value;
  const option = popup?.children[active.value] as HTMLElement | undefined;
  if (!popup || !option) return;
  const below = option.offsetTop + option.offsetHeight - popup.clientHeight;
  if (option.offsetTop < popup.scrollTop) popup.scrollTop = option.offsetTop;
  else if (below > popup.scrollTop) popup.scrollTop = below;
}

async function show(): Promise<void> {
  const box = field.value!;
  box.focus({ preventScroll: true });
  name.value = box.labels?.[0]?.textContent?.trim();
  active.value = chosen.value >= 0 ? chosen.value : enabled(0, 1);
  typed = "";
  open.value = true;
  await nextTick();
  // The top layer: above a dialog, and free of the transforms and clipping of the ancestors.
  if (topLayer) list.value?.showPopover();
  place();
}

function close(): void {
  open.value = false;
}

function activate(index: number): void {
  if (!props.options[index]?.disabled) active.value = index;
}

function pick(index: number): void {
  if (props.options[index]?.disabled) return;
  close();
  choose(index);
}

async function move(index: number): Promise<void> {
  active.value = index;
  await nextTick();
  reveal();
}

function onKeydown(event: KeyboardEvent): void {
  const { key } = event;
  if (event.ctrlKey || event.metaKey) return;
  const searching = typed !== "" && event.timeStamp - typedAt <= SEARCH_MS;
  const letter = key.length === 1 && !event.altKey && (key !== " " || searching);
  const from = open.value ? active.value : chosen.value;
  if (key === "Tab") return close();
  if (letter) {
    const index = found(event, from);
    if (index >= 0) void (open.value ? move(index) : choose(index));
  } else if (!open.value) {
    const opens = key === "Enter" || key === " " || key === "F4" || (event.altKey && key === "ArrowDown");
    const to = event.altKey ? undefined : moved(key, from);
    if (opens) void show();
    else if (to !== undefined) choose(to);
    else return;
  } else if (key === "Enter" || key === " " || key === "F4" || (event.altKey && key === "ArrowUp")) {
    pick(active.value);
  } else if (key === "Escape") {
    close();
  } else {
    const to = moved(key, from);
    if (to === undefined) return;
    void move(to);
  }
  // A key used here is not also a shortcut, and Escape does not close the dialog around.
  event.preventDefault();
  event.stopPropagation();
}

const inside = (target: EventTarget | null) =>
  target instanceof Node && (!!field.value?.contains(target) || !!list.value?.contains(target));

/** As with a native drop-down, a click on the label focuses the field and does not open it. */
function onLabelClick(event: MouseEvent): void {
  const label = event.target instanceof Element ? event.target.closest("label") : null;
  if (!label || label.control !== field.value) return;
  event.preventDefault();
  field.value?.focus();
}
document.addEventListener("click", onLabelClick, true);

defineExpose({ focus: () => field.value?.focus() });

function onPointerDown(event: Event): void {
  if (!inside(event.target)) close();
}
function onScroll(event: Event): void {
  if (!inside(event.target)) place();
}
function listen(on: boolean): void {
  const change = on ? "addEventListener" : "removeEventListener";
  document[change]("pointerdown", onPointerDown, true);
  document[change]("scroll", onScroll, true);
  window[change]("resize", close);
}
watch(open, listen);
onBeforeUnmount(() => {
  listen(false);
  document.removeEventListener("click", onLabelClick, true);
});
</script>

<template>
  <button
    v-bind="$attrs"
    ref="field"
    type="button"
    class="select-field"
    role="combobox"
    aria-haspopup="listbox"
    :aria-expanded="open"
    :aria-controls="open ? id : undefined"
    :aria-activedescendant="open && active >= 0 ? optionId(active) : undefined"
    @click="open ? close() : show()"
    @keydown="onKeydown"
    @keyup.space.prevent
    @blur="close"
  >
    <span class="select-value">
      <span>{{ options[chosen]?.label }}</span>
      <!-- Unseen: the field is as wide as its longest option, whatever is chosen. -->
      <span v-for="option in options" :key="option.value" class="select-sizer" :data-label="option.label" aria-hidden="true"></span>
    </span>
    <svg class="select-chevron" viewBox="0 0 12 12" width="12" height="12" aria-hidden="true">
      <path d="M3 4.5l3 3 3-3" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" />
    </svg>
  </button>
  <!-- The pointer must not take the focus from the field. -->
  <span v-if="open" :id="id" ref="list" class="select-popup" role="listbox" :popover="topLayer ? 'manual' : undefined" tabindex="-1" :aria-label="name" @mousedown.prevent>
    <span
      v-for="(option, index) in options"
      :id="optionId(index)"
      :key="option.value"
      class="select-option"
      :class="{ active: index === active }"
      role="option"
      :aria-selected="index === chosen"
      :aria-disabled="option.disabled || undefined"
      @mousemove="activate(index)"
      @click="pick(index)"
    >
      <span>{{ option.label }}</span>
      <span class="select-check" aria-hidden="true">✓</span>
    </span>
  </span>
</template>
