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
  "configuration",
] as const;
export type Screen = (typeof screens)[number];
/** The first launch is a screen of its own, outside the sections. */
export type Place = Screen | "welcome";

export interface Route {
  screen: Place;
  /** What the screen shows, for a detail screen. */
  item: string | null;
}

export function href(screen: Place, item?: string): string {
  return item === undefined ? `#/${screen}` : `#/${screen}/${encodeURIComponent(item)}`;
}

/** Anything unknown or malformed leads to the overview. */
export function parse(hash: string): Route {
  const [, name, item] = hash.split("/");
  const screen =
    name === "welcome" ? name : (screens.find((s) => s === name) ?? "overview");
  try {
    return { screen, item: item ? decodeURIComponent(item) : null };
  } catch {
    return { screen, item: null };
  }
}

export function useRoute() {
  const route = shallowRef(parse(location.hash));
  const update = () => {
    const next = parse(location.hash);
    if (next.screen !== route.value.screen || next.item !== route.value.item) route.value = next;
  };
  window.addEventListener("hashchange", update);
  onUnmounted(() => window.removeEventListener("hashchange", update));
  return route;
}
