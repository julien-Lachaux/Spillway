// Keyboard shortcuts. Those of a single character can be changed or turned off in the
// configuration (WCAG 2.1.4) and are ignored in a form field or a dialog. Ctrl K always opens
// the command palette.
import { onMounted, onUnmounted } from "vue";

import { actions, type Action } from "./keys";
import { href, type Screen } from "./route";

/** How long after `g` the letter is still awaited. */
const WAIT_MS = 1500;

export function useShortcuts(options: {
  enabled: () => boolean;
  keys: () => Record<Action, string>;
  palette: () => void;
  help: () => void;
  contextHelp: () => void;
  sidebar: () => void;
  back: () => void;
  forward: () => void;
  refresh: () => void;
}): void {
  let since = Number.NEGATIVE_INFINITY;
  function onKey(event: KeyboardEvent): void {
    const target = event.target instanceof HTMLElement ? event.target : null;
    const waiting = event.timeStamp - since < WAIT_MS;
    since = Number.NEGATIVE_INFINITY;
    if (target?.closest("[role=dialog], [role=alertdialog]")) return;
    const key = event.key.toLowerCase();
    if ((event.ctrlKey || event.metaKey) && !event.altKey && key === "k") {
      event.preventDefault();
      options.palette();
      return;
    }
    // Keys that write nothing: taken even from a field, and even without single-character keys.
    const plain = !event.ctrlKey && !event.metaKey && !event.shiftKey;
    const always =
      event.ctrlKey && !event.altKey && !event.shiftKey && !event.metaKey && key === "b"
        ? options.sidebar
        : plain && event.altKey && key === "arrowleft"
        ? options.back
        : plain && event.altKey && key === "arrowright"
          ? options.forward
          : plain && !event.altKey && key === "f5"
            ? options.refresh
            : undefined;
    if (always) {
      event.preventDefault();
      always();
      return;
    }
    const typing = target?.closest("input, textarea, [role=combobox], [contenteditable]");
    if (!options.enabled() || typing || event.ctrlKey || event.metaKey || event.altKey) return;
    const keys = options.keys();
    let run: (() => void) | undefined;
    if (waiting) {
      const found = actions.find((a) => a.startsWith("go:") && keys[a] === key);
      if (found) run = () => (location.hash = href(found.slice(3) as Screen));
    } else if (key === "g") {
      since = event.timeStamp;
    } else if (key === keys.palette) {
      run = options.palette;
    } else if (key === keys["workspace-new"]) {
      run = () => (location.hash = href("workspaces", "new"));
    } else if (key === keys["task-new"]) {
      run = () => (location.hash = href("tasks", "new"));
    } else if (key === keys.help) {
      run = options.help;
    } else if (key === keys["context-help"]) {
      run = options.contextHelp;
    }
    if (run) {
      event.preventDefault();
      run();
    }
  }
  onMounted(() => window.addEventListener("keydown", onKey));
  onUnmounted(() => window.removeEventListener("keydown", onKey));
}
