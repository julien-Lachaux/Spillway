// The data is read again by itself while the window is looked at, and as soon as it is again.
import { onMounted, onUnmounted } from "vue";

/** Every reading opens connections to each environment: often enough to see one that went away. */
export const REFRESH_MS = 60_000;
/** Back in the window after this long, it reads at once. Shorter than the watch of the shell, so that
 * the window opened from an alert has what the alert said. */
const STALE_MS = 30_000;
/** This workstation alone, which opens no connection. */
export const FOLLOW_MS = 5_000;

export function useRefresh(refresh: () => Promise<void>, follow: () => Promise<void>): void {
  let timer: ReturnType<typeof setTimeout> | undefined;
  let next: ReturnType<typeof setTimeout> | undefined;
  /** One reading of this workstation at a time. */
  let following = false;
  /** The time came while the window was hidden. */
  let due = false;
  let last = Date.now();
  let gone = false;

  function arm(): void {
    clearTimeout(timer);
    if (!gone) timer = setTimeout(tick, REFRESH_MS);
  }
  async function tick(): Promise<void> {
    due = document.hidden;
    if (due) return;
    last = Date.now();
    await refresh();
    arm();
  }
  async function look(): Promise<void> {
    if (following || gone) return;
    clearTimeout(next);
    following = true;
    try {
      if (!document.hidden) await follow();
    } finally {
      following = false;
      if (!gone) next = setTimeout(look, FOLLOW_MS);
    }
  }
  function seen(): void {
    if (document.hidden) return;
    if (due || Date.now() - last > STALE_MS) void tick();
    // Back from a terminal, what was done there shows at once.
    else void look();
  }

  onMounted(() => {
    document.addEventListener("visibilitychange", seen);
    window.addEventListener("focus", seen);
    arm();
    next = setTimeout(look, FOLLOW_MS);
  });
  onUnmounted(() => {
    gone = true;
    clearTimeout(timer);
    clearTimeout(next);
    document.removeEventListener("visibilitychange", seen);
    window.removeEventListener("focus", seen);
  });
}
