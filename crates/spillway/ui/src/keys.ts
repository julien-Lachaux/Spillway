// The keys of the interface: `g` then a letter goes to a section; a few actions have one key.
// The operator may choose others. Letters of the validated prototype where it has the section.
import { screens, type Screen } from "./route";

export type Action = `go:${Screen}` | "palette" | "task-new";

const letters: Record<Screen, string> = {
  overview: "a",
  environments: "e",
  groups: "r",
  projects: "p",
  workspaces: "s",
  runners: "u",
  orchestrator: "o",
  tasks: "t",
  activity: "n",
  notifications: "i",
  journal: "j",
  configuration: "c",
};

export const actions: Action[] = [
  ...screens.map((screen): Action => `go:${screen}`),
  "palette",
  "task-new",
];

export const defaultKeys = Object.fromEntries([
  ...screens.map((screen) => [`go:${screen}`, letters[screen]]),
  ["palette", "/"],
  ["task-new", "t"],
]) as Record<Action, string>;

/** The keys in use: the operator's over the defaults. */
export function keysOf(chosen: Record<string, string>): Record<Action, string> {
  return { ...defaultKeys, ...chosen };
}

const isSection = (action: Action) => action.startsWith("go:");

/** Why `key` cannot be given to `action`: not a usable key, or the action that has it. */
export function refusal(
  keys: Record<Action, string>,
  action: Action,
  key: string,
): { invalid: true } | { taken: Action } | null {
  // After `g`, a letter. Alone, a letter other than `g`, or `/` or `?`.
  const usable = isSection(action) ? /^[a-z]$/ : /^[a-fh-z/?]$/;
  if (!usable.test(key)) return { invalid: true };
  const taken = actions.find(
    (other) => other !== action && isSection(other) === isSection(action) && keys[other] === key,
  );
  return taken ? { taken } : null;
}
