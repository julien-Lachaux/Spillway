// Which page helps with what is shown: a screen, or an error. Headings are those of the English
// pages; tests/documentation.test.ts checks that each exists.
import type { Route } from "../route";
import { pageOf, place, type Place } from "./pages";
import { plain } from "./markdown";

const configuration: Record<string, string> = {
  github: "guide/github",
  providers: "model-routing",
  versions: "install",
  limits: "guide/environments#limits-and-alerts",
  alerts: "guide/environments#limits-and-alerts",
  shortcuts: "desktop",
};
const firstLaunch = ["guide/environments#add-a-machine", "guide/github", "guide/start#create-or-link-a-project"];

/** The topic of each screen; a detail screen may have its own. */
export function topicOf({ screen, item }: Pick<Route, "screen" | "item">): string {
  switch (screen) {
    case "environments":
      return "guide/environments";
    case "add-environment":
      return "guide/environments#add-a-machine";
    case "runners":
      return "guide/environments#roles";
    case "groups":
      return "glossary";
    case "projects":
      return item === null ? "guide/start#create-or-link-a-project" : "guide/repository";
    case "new-project":
      return "guide/start#create-or-link-a-project";
    case "link-github":
      return "guide/github#link-your-account";
    case "workspaces":
      return "guide/workspaces";
    case "orchestrator":
    case "tasks":
    case "activity":
      return "guide/tasks";
    case "rules":
      return "guide/rules";
    case "notifications":
    case "journal":
      return "guide/troubleshooting";
    case "configuration":
      return configuration[item ?? "github"] ?? "guide/github";
    case "welcome":
      return firstLaunch[Number(item ?? 1) - 1] ?? "guide/start";
    default:
      return "guide/start";
  }
}
export const helpFor = (route: Pick<Route, "screen" | "item">): Place => place(topicOf(route));

/** The code of a refusal: alone, first before a colon, or last between parentheses. */
const isCode = (error: string, code: string) =>
  error === code || error.startsWith(`${code}:`) || error.endsWith(`(${code})`);

/**
 * The part of the troubleshooting page about an error, found by the message or the code its tables
 * list. `null`: the page says nothing about it.
 */
export function helpForError(error: string): Place | null {
  const page = pageOf("en", "guide/troubleshooting");
  let part: string | null = null;
  for (const block of page?.blocks ?? []) {
    if (block.kind === "heading") part = block.id;
    if (block.kind !== "table") continue;
    for (const [known = []] of block.rows) {
      for (const one of known) {
        if (one.kind !== "code") continue;
        const said = plain([one]);
        if (said.includes(" ") ? error.includes(said) : isCode(error, said)) {
          return { page: "guide/troubleshooting", part };
        }
      }
    }
  }
  return null;
}
