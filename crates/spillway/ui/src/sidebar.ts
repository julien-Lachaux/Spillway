/**
 * The sidebar: its width, dragged by its edge down to a notch where only the pictures are left, and
 * whether it is there at all. Preferences of this workstation, kept by the view itself.
 */
import { computed, onMounted, onUnmounted, ref, watch } from "vue";

const WIDTH = "spillway.sidebar.width";
const HIDDEN = "spillway.sidebar.hidden";
/** Written by the versions that only folded the sidebar: read once. */
const FOLDED = "spillway.sidebar.folded";

export const ICONS = 60;
export const DEFAULT = 228;
export const MIN = 184;
export const MAX = 280;
/** Dragged under this, the sidebar goes to its pictures; over it, back to its words. */
const NOTCH = 130;
/** One press of an arrow. */
const STEP = 16;
/** How long the pointer rests on the left edge before a hidden sidebar comes. */
export const DWELL_MS = 250;
/** Out of the sidebar this long, it hides again: a short slip outside is forgiven. */
export const LEAVE_MS = 350;
/** A window under this width starts on the pictures. */
export const NARROW = "(max-width: 1000px)";

/** The width given for the one asked for: the pictures, or enough for the words. */
export function fit(asked: number): number {
  return asked < NOTCH ? ICONS : Math.round(Math.min(MAX, Math.max(MIN, asked)));
}

function read(key: string): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}

function write(key: string, value: string): void {
  try {
    localStorage.setItem(key, value);
  } catch {
    // Kept until the window closes.
  }
}

/** What was left the last time; anything else than a width is the default. */
function kept(): number {
  const width = read(WIDTH);
  if (width === null) return read(FOLDED) === "true" ? ICONS : DEFAULT;
  return /^\d{1,4}$/.test(width) ? fit(Number(width)) : DEFAULT;
}

export function useSidebar() {
  const wide = ref(kept());
  watch(wide, (now) => write(WIDTH, String(now)), { flush: "sync" });
  const hidden = ref(read(HIDDEN) === "true");
  watch(hidden, (now) => write(HIDDEN, String(now)), { flush: "sync" });

  // What is chosen in a narrow window is not kept for the others.
  const query = window.matchMedia?.(NARROW);
  const narrow = ref(query?.matches ?? false);
  const inNarrow = ref(ICONS);
  const onQuery = () => (narrow.value = query.matches);
  onMounted(() => query?.addEventListener("change", onQuery));
  onUnmounted(() => query?.removeEventListener("change", onQuery));

  const width = computed({
    get: () => (narrow.value ? inNarrow.value : wide.value),
    set: (asked: number) => {
      (narrow.value ? inNarrow : wide).value = fit(asked);
    },
  });
  /** The last width with words, to come back to from the pictures. */
  let words = width.value > ICONS ? width.value : DEFAULT;
  watch(
    width,
    (now) => {
      if (now > ICONS) words = now;
    },
    { flush: "sync" },
  );

  const dragging = ref(false);
  function drag(event: PointerEvent): void {
    if (event.button !== 0) return;
    const handle = event.currentTarget as HTMLElement;
    const start = event.clientX - width.value;
    handle.focus();
    handle.setPointerCapture(event.pointerId);
    dragging.value = true;
    const move = (e: PointerEvent) => (width.value = e.clientX - start);
    const end = () => {
      dragging.value = false;
      handle.removeEventListener("pointermove", move);
      handle.removeEventListener("pointerup", move);
      handle.removeEventListener("lostpointercapture", end);
    };
    handle.addEventListener("pointermove", move);
    handle.addEventListener("pointerup", move);
    handle.addEventListener("lostpointercapture", end);
  }

  /** The keys of a window splitter: the arrows, both ends, and Enter to fold and unfold. */
  function resizeKey(event: KeyboardEvent): void {
    if (event.ctrlKey || event.altKey || event.metaKey) return;
    const now = width.value;
    const next: Record<string, number> = {
      ArrowLeft: now <= MIN ? ICONS : Math.max(MIN, now - STEP),
      ArrowRight: now === ICONS ? MIN : now + STEP,
      Home: ICONS,
      End: MAX,
      Enter: now === ICONS ? words : ICONS,
    };
    const asked = next[event.key];
    if (asked === undefined) return;
    event.preventDefault();
    width.value = asked;
  }

  /** Hidden, but shown over the screen while the pointer is on it. */
  const peeking = ref(false);
  let timer: ReturnType<typeof setTimeout> | undefined;
  /** A finger has no hover, and a held button is dragging something else. */
  function enterEdge(event: PointerEvent): void {
    if (event.pointerType === "touch" || event.buttons) return;
    clearTimeout(timer);
    timer = setTimeout(() => (peeking.value = true), DWELL_MS);
  }
  /**
   * The sidebar slides in over a pointer that may already be gone: it then never enters it, so
   * leaving the edge for anything else sends it away too.
   */
  function leaveEdge(event: PointerEvent): void {
    if (!peeking.value) clearTimeout(timer);
    else if (!(event.relatedTarget instanceof Element && event.relatedTarget.closest("#sidebar"))) leave();
  }
  function enter(): void {
    if (peeking.value) clearTimeout(timer);
  }
  function leave(): void {
    if (!peeking.value || dragging.value) return;
    clearTimeout(timer);
    timer = setTimeout(() => (peeking.value = false), LEAVE_MS);
  }
  /** Hides the sidebar, or keeps the one shown for good. */
  function toggle(): void {
    clearTimeout(timer);
    peeking.value = false;
    hidden.value = !hidden.value;
  }
  /** Sends away a sidebar come from the edge; `false` when there is none. */
  function escape(): boolean {
    if (!peeking.value) return false;
    clearTimeout(timer);
    peeking.value = false;
    return true;
  }
  onUnmounted(() => clearTimeout(timer));

  return {
    hidden,
    peeking,
    enterEdge,
    leaveEdge,
    enter,
    leave,
    toggle,
    escape,
    width,
    folded: computed(() => width.value === ICONS),
    dragging,
    drag,
    resizeKey,
    reset: () => {
      width.value = DEFAULT;
    },
  };
}
