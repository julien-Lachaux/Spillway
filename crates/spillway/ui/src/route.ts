// Navigation by the URL fragment: no router package for a handful of screens.
import { onUnmounted, shallowRef } from "vue";

export const screens = [
  "overview",
  "environments",
  "groups",
  "projects",
  "workspaces",
  "runners",
  "orchestrator",
  "tasks",
  "activity",
  "notifications",
  "journal",
  "rules",
  "configuration",
  "docs",
] as const;
export type Screen = (typeof screens)[number];
/** The sections of the sidebar. Tasks are a tab of the orchestrator; activity is in the palette; a
 * workspace is reached from its project or its environment. */
export type Section = Exclude<Screen, "workspaces" | "tasks" | "activity">;
export const sections = screens.filter((s): s is Section => s !== "workspaces" && s !== "tasks" && s !== "activity");
/** Screens outside the sections: the first launch, and the three things it asks for; a new group; and
 * what waits for the approval of the operator. */
export const places = ["approvals", "welcome", "add-environment", "new-project", "new-group", "link-github"] as const;
/** Reached from where they start, and from the list of the projects: never from the palette. */
export const followed = ["deployment", "brief"] as const;
export type Place = Screen | (typeof places)[number] | (typeof followed)[number];

export interface Route {
  screen: Place;
  /** What the screen shows, for a detail screen. */
  item: string | null;
  /** A part of that screen to open on. */
  part: string | null;
}

export function href(screen: Place, item?: string, part?: string): string {
  if (item === undefined) return `#/${screen}`;
  const to = `#/${screen}/${encodeURIComponent(item)}`;
  return part === undefined ? to : `${to}/${part}`;
}

/** Anything unknown or malformed leads to the overview. */
export function parse(hash: string): Route {
  const [, name, item, part = null] = hash.split("/");
  const screen: Place = [...places, ...followed].find((p) => p === name) ?? screens.find((s) => s === name) ?? "overview";
  // The list of the workspaces and its form are gone, not their old addresses: the projects show them.
  if (screen === "workspaces" && (!item || item === "new")) return { screen: "projects", item: null, part: null };
  try {
    return { screen, item: item ? decodeURIComponent(item) : null, part };
  } catch {
    return { screen, item: null, part: null };
  }
}

/**
 * How many screens of this window are behind the current one. Each entry of the history carries its
 * depth, so that going back, by the button or otherwise, finds it again.
 */
export function useHistory() {
  const depth = shallowRef(0);
  /** The deepest entry still ahead: a new screen drops what was after it. */
  const furthest = shallowRef(0);
  const mark = () => {
    const known = (history.state as { depth?: unknown } | null)?.depth;
    if (typeof known === "number") {
      depth.value = known;
      furthest.value = Math.max(furthest.value, known);
    } else {
      // A new entry: one further than the one left.
      depth.value += 1;
      furthest.value = depth.value;
      history.replaceState({ depth: depth.value }, "");
    }
  };
  depth.value = -1;
  mark();
  window.addEventListener("hashchange", mark);
  onUnmounted(() => window.removeEventListener("hashchange", mark));
  return { depth, furthest };
}

/** Another screen in place of this one: going back does not return to it. */
export function replace(hash: string): void {
  history.replaceState(history.state, "", hash);
  window.dispatchEvent(new HashChangeEvent("hashchange"));
}

export function useRoute() {
  const route = shallowRef(parse(location.hash));
  const update = () => {
    const next = parse(location.hash);
    const { screen, item, part } = route.value;
    if (next.screen !== screen || next.item !== item || next.part !== part) route.value = next;
  };
  window.addEventListener("hashchange", update);
  onUnmounted(() => window.removeEventListener("hashchange", update));
  return route;
}
