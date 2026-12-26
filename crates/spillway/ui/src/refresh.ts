// The data is read again by itself while the window is looked at, and as soon as it is again.
import { onMounted, onUnmounted } from "vue";

/** Every reading opens connections to each environment: often enough to see one that went away. */
export const REFRESH_MS = 60_000;

export function useRefresh(refresh: () => Promise<void>): void {
  let timer: ReturnType<typeof setTimeout> | undefined;
  /** The time came while the window was hidden. */
  let due = false;
  let gone = false;

  function arm(): void {
    clearTimeout(timer);
    if (!gone) timer = setTimeout(tick, REFRESH_MS);
  }
  async function tick(): Promise<void> {
    due = document.hidden;
    if (due) return;
    await refresh();
    arm();
  }
  function seen(): void {
    if (due && !document.hidden) void tick();
  }

  onMounted(() => {
    document.addEventListener("visibilitychange", seen);
    arm();
  });
  onUnmounted(() => {
    gone = true;
    clearTimeout(timer);
    document.removeEventListener("visibilitychange", seen);
  });
}
