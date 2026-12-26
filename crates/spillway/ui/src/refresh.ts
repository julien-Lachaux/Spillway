// The data is read again by itself while the window is looked at, and as soon as it is again.
import { onMounted, onUnmounted } from "vue";

/** Every reading opens connections to each environment: often enough to see one that went away. */
export const REFRESH_MS = 60_000;
/** Back in the window after this long, it reads at once. Shorter than the watch of the shell, so that
 * the window opened from an alert has what the alert said. */
const STALE_MS = 30_000;

export function useRefresh(refresh: () => Promise<void>): void {
  let timer: ReturnType<typeof setTimeout> | undefined;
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
  function seen(): void {
    if (!document.hidden && (due || Date.now() - last > STALE_MS)) void tick();
  }

  onMounted(() => {
    document.addEventListener("visibilitychange", seen);
    window.addEventListener("focus", seen);
    arm();
  });
  onUnmounted(() => {
    gone = true;
    clearTimeout(timer);
    document.removeEventListener("visibilitychange", seen);
    window.removeEventListener("focus", seen);
  });
}
