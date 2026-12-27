/** The sidebar folded to its icons: a preference of this workstation, kept by the view itself. */
import { ref, watch, type Ref } from "vue";

const KEY = "spillway.sidebar.folded";

function kept(): boolean {
  try {
    return localStorage.getItem(KEY) === "true";
  } catch {
    return false;
  }
}

/** Whether the sidebar is folded, as it was left the last time; a change is kept at once. */
export function useFolded(): Ref<boolean> {
  const folded = ref(kept());
  watch(
    folded,
    (now) => {
      try {
        localStorage.setItem(KEY, String(now));
      } catch {
        // Kept until the window closes.
      }
    },
    { flush: "sync" },
  );
  return folded;
}
