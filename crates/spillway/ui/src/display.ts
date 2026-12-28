/**
 * How the window looks: its zoom, and its main colour. Preferences of this workstation, kept by the
 * view itself, as the width of the sidebar is.
 */
import { onMounted, onUnmounted, readonly, ref, type InjectionKey, type Ref } from "vue";

import type { AppWindow } from "./data/window";

const ZOOM = "spillway.display.zoom";
const ACCENT = "spillway.display.accent";

/** In percent. Up to 200 (WCAG 1.4.4). */
export const zooms = [80, 90, 100, 110, 125, 150, 175, 200] as const;
export type Zoom = (typeof zooms)[number];
export const DEFAULT: Zoom = 100;

/** The main colours, whose values are in the tokens; the first one is the default. */
export const accents = ["pink", "violet", "blue", "cyan", "green", "yellow", "orange"] as const;
export type Accent = (typeof accents)[number];

/** The scroll of one step, in pixels: a notch of a wheel gives more, a touchpad gives crumbs of it. */
const NOTCH = 60;
/** What a line of scroll is worth, where the wheel counts in lines. */
const LINE = 33;
/** Between two steps: a wheel turned fast does not cross the whole scale. */
const REST_MS = 60;
/** How long the new zoom stays written over the screen. */
export const SAID_MS = 1400;

function read(key: string): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}

function keep(key: string, value: string): void {
  try {
    localStorage.setItem(key, value);
  } catch {
    // Kept until the window closes.
  }
}

/** What was left the last time; anything else than a step is the default. */
export function keptZoom(): Zoom {
  const kept = read(ZOOM);
  return zooms.find((step) => String(step) === kept) ?? DEFAULT;
}

/** What was left the last time; anything else than one of the colours is the default. */
export function keptAccent(): Accent {
  const kept = read(ACCENT);
  return accents.find((one) => one === kept) ?? accents[0];
}

/** Draws the window at this zoom. One that refuses stays as it is: nothing depends on it. */
export async function draw(frame: AppWindow, zoom: Zoom): Promise<void> {
  try {
    await frame.setZoom(zoom / 100);
  } catch (error) {
    console.warn("The zoom of the window did not change", error);
  }
}

/** The next step in a direction, or the same one at the end of the scale. */
export function stepped(from: Zoom, by: 1 | -1): Zoom {
  return zooms[zooms.indexOf(from) + by] ?? from;
}

export interface Display {
  zoom: Readonly<Ref<Zoom>>;
  /** Changed by the wheel or the keys a moment ago: said over the screen. */
  said: Readonly<Ref<boolean>>;
  /** From the settings, which show it already. */
  setZoom: (zoom: Zoom) => void;
  accent: Readonly<Ref<Accent>>;
  setAccent: (accent: Accent) => void;
}
export const displayKey: InjectionKey<Display> = Symbol("display");

export function useDisplay(frame: AppWindow): Display {
  const zoom = ref(keptZoom());
  const said = ref(false);
  function setZoom(next: Zoom): void {
    if (next === zoom.value) return;
    zoom.value = next;
    keep(ZOOM, String(next));
    void draw(frame, next);
  }

  const accent = ref(keptAccent());
  /** By an attribute of the root, which src/tokens.css reads: the content policy refuses a style. */
  const paint = () => (document.documentElement.dataset.accent = accent.value);
  paint();
  function setAccent(next: Accent): void {
    accent.value = next;
    keep(ACCENT, next);
    paint();
  }

  let quiet: ReturnType<typeof setTimeout> | undefined;
  /** At the end of the scale nothing changes, but it is said again: the gesture was heard. */
  function change(next: Zoom): void {
    setZoom(next);
    said.value = true;
    clearTimeout(quiet);
    quiet = setTimeout(() => (said.value = false), SAID_MS);
  }

  let scrolled = 0;
  let last = Number.NEGATIVE_INFINITY;
  function onWheel(event: WheelEvent): void {
    if (!event.ctrlKey || event.altKey || event.metaKey || event.deltaY === 0) return;
    // Nor does what is under the pointer scroll.
    event.preventDefault();
    if (event.timeStamp - last < REST_MS) return;
    const pixels = event.deltaMode === WheelEvent.DOM_DELTA_PIXEL ? event.deltaY : event.deltaY * LINE;
    if (Math.sign(pixels) !== Math.sign(scrolled)) scrolled = 0;
    scrolled += pixels;
    if (Math.abs(scrolled) < NOTCH) return;
    change(stepped(zoom.value, scrolled < 0 ? 1 : -1));
    scrolled = 0;
    last = event.timeStamp;
  }

  /** From anywhere, a field or a dialog included: these keys write nothing. */
  function onKey(event: KeyboardEvent): void {
    if (!event.ctrlKey || event.altKey || event.metaKey) return;
    const { key, code } = event;
    if (key === "+" || key === "=") change(stepped(zoom.value, 1));
    else if (key === "-") change(stepped(zoom.value, -1));
    // By its place too: on a French keyboard, this key alone writes "à".
    else if (key === "0" || code === "Digit0") change(DEFAULT);
    else return;
    event.preventDefault();
  }

  // While capturing: a dialog keeps some of these events to itself.
  onMounted(() => {
    window.addEventListener("wheel", onWheel, { capture: true, passive: false });
    window.addEventListener("keydown", onKey, true);
  });
  onUnmounted(() => {
    window.removeEventListener("wheel", onWheel, true);
    window.removeEventListener("keydown", onKey, true);
    clearTimeout(quiet);
  });
  return { zoom: readonly(zoom), said: readonly(said), setZoom, accent: readonly(accent), setAccent };
}
