// `g` then a letter goes to a section, with the letters of the validated prototype. They can be
// turned off in the configuration (WCAG 2.1.4), and are ignored in a form field and in a dialog.
import { onMounted, onUnmounted } from "vue";

import { href, type Screen } from "./route";

export const shortcuts: Record<Screen, string> = {
  overview: "a",
  environments: "e",
  projects: "p",
  workspaces: "s",
  runners: "u",
  orchestrator: "o",
  tasks: "t",
  activity: "n",
  journal: "j",
  configuration: "c",
};

/** How long after `g` the letter is still awaited. */
const WAIT_MS = 1500;

export function useShortcuts(enabled: () => boolean): void {
  let since = Number.NEGATIVE_INFINITY;
  function onKey(event: KeyboardEvent): void {
    const target = event.target;
    // A letter typed in a field or in a dialog is not a command of the page.
    const elsewhere =
      target instanceof HTMLElement &&
      target.closest("input, textarea, select, [contenteditable], [role=dialog], [role=alertdialog]");
    const waiting = event.timeStamp - since < WAIT_MS;
    since = Number.NEGATIVE_INFINITY;
    if (!enabled() || elsewhere || event.ctrlKey || event.metaKey || event.altKey) return;
    const key = event.key.toLowerCase();
    if (waiting) {
      const found = Object.entries(shortcuts).find(([, letter]) => letter === key);
      if (!found) return;
      event.preventDefault();
      location.hash = href(found[0] as Screen);
    } else if (key === "g") {
      since = event.timeStamp;
    }
  }
  onMounted(() => window.addEventListener("keydown", onKey));
  onUnmounted(() => window.removeEventListener("keydown", onKey));
}
