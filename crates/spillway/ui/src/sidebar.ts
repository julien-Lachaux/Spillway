/**
 * The width of the sidebar, dragged by its edge down to a notch where only the pictures are left.
 * A preference of this workstation, kept by the view itself.
 */
import { computed, onMounted, onUnmounted, ref, watch } from "vue";

const WIDTH = "spillway.sidebar.width";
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

/** What was left the last time; anything else than a width is the default. */
function kept(): number {
  const width = read(WIDTH);
  if (width === null) return read(FOLDED) === "true" ? ICONS : DEFAULT;
  return /^\d{1,4}$/.test(width) ? fit(Number(width)) : DEFAULT;
}

export function useSidebar() {
  const wide = ref(kept());
  watch(
    wide,
    (now) => {
      try {
        localStorage.setItem(WIDTH, String(now));
      } catch {
        // Kept until the window closes.
      }
    },
    { flush: "sync" },
  );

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

  return {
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
