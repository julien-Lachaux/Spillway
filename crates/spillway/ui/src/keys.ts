// The keys of the interface: `g` then a letter goes to a section; a few actions have one key.
// The operator may choose others. Letters of the validated prototype where it has the section.
import { screens, type Screen } from "./route";

/** The actions with a key of their own, outside `g`. */
export type OwnAction = "palette" | "workspace-new" | "task-new" | "help";
export type Action = `go:${Screen}` | OwnAction;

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
  "workspace-new",
  "task-new",
  "help",
];

export const defaultKeys = Object.fromEntries([
  ...screens.map((screen) => [`go:${screen}`, letters[screen]]),
  ["palette", "/"],
  ["workspace-new", "n"],
  ["task-new", "t"],
  ["help", "?"],
]) as Record<Action, string>;

const isSection = (action: Action) => action.startsWith("go:");

/**
 * The keys in use: the operator's over the defaults. A default the operator gave to another action
 * before it existed leaves its own action without a key (`""`).
 */
export function keysOf(chosen: Record<string, string>): Record<Action, string> {
  const keys = { ...defaultKeys, ...chosen };
  for (const action of actions) {
    const taken = actions.some(
      (other) => isSection(other) === isSection(action) && chosen[other] === keys[action],
    );
    if (chosen[action] === undefined && taken) keys[action] = "";
  }
  return keys;
}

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
