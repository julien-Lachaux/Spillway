// Which page helps with what is shown: a screen, or an error. Headings are those of the English
// pages; tests/documentation.test.ts checks that each exists.
import type { SetupStep } from "../github-setup";
import type { RepositoryStep } from "../repository";
import type { Route } from "../route";
import { pageOf, place, type Place } from "./pages";
import { plain } from "./markdown";

const configuration: Record<string, string> = {
  github: "guide/github",
  providers: "guide/tasks#model-providers",
  approvals: "guide/workspaces#commands-to-approve",
  versions: "install",
  limits: "guide/environments#limits-and-alerts",
  alerts: "guide/environments#limits-and-alerts",
  notifications: "desktop",
  shortcuts: "desktop",
};
const firstLaunch = ["guide/environments#add-a-machine", "guide/github", "guide/start#create-or-link-a-project"];

/** The topic of each guided step. */
export const setupTopic: Record<SetupStep, string> = {
  app: "guide/github#create-your-app",
  client: "guide/github#save-the-client-id",
  link: "guide/github#link-your-account",
  install: "guide/github#install-the-app-on-your-repositories",
};
export const repositoryTopic: Record<RepositoryStep, string> = {
  access: "guide/repository#give-the-app-access",
  key: "guide/repository#add-the-deploy-key",
  rules: "guide/repository#import-the-rules",
  branch: "guide/repository#choose-the-default-branch",
};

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
    case "new-group":
      return "guide/groups";
    case "projects":
      return item === null ? "guide/start#create-or-link-a-project" : "guide/repository";
    case "new-project":
    case "deployment":
      return "guide/start#create-or-link-a-project";
    case "brief":
      return "guide/start#describe-the-project";
    case "approvals":
      return "guide/workspaces#commands-to-approve";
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
    case "overview":
    case "docs":
      return "guide/start";
  }
}
export const helpFor = (route: Pick<Route, "screen" | "item">): Place => place(topicOf(route));

/**
 * The part of the troubleshooting page about an error, found by its code, or by the words of the
 * core, which its tables list. Never by the sentence shown, which is translated and may change.
 * `null`: the page says nothing about it.
 */
export function helpForError(code: string | null, words: string | null = null): Place | null {
  const page = pageOf("en", "guide/troubleshooting");
  let part: string | null = null;
  let byCode: Place | null = null;
  for (const block of page?.blocks ?? []) {
    if (block.kind === "heading") part = block.id;
    if (block.kind !== "table") continue;
    for (const [known = []] of block.rows) {
      for (const one of known) {
        if (one.kind !== "code") continue;
        const said = plain([one]);
        const here = { page: "guide/troubleshooting", part };
        // The words are more precise than a code that several errors share.
        if (said.includes(" ")) {
          if (words?.includes(said)) return here;
        } else if (said === code) byCode ??= here;
      }
    }
  }
  return byCode;
}
