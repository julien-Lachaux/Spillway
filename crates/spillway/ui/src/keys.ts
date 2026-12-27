// The keys of the interface: `g` then a letter goes to a section; a few actions have one key.
// The operator may choose others. Letters of the validated prototype where it has the section.
import { sections, type Section } from "./route";

/** The actions with a key of their own, outside `g`. */
export type OwnAction = "palette" | "workspace-new" | "task-new" | "help" | "context-help";
export type Action = `go:${Section}` | OwnAction;

const letters: Record<Section, string> = {
  overview: "a",
  environments: "e",
  groups: "r",
  projects: "p",
  workspaces: "s",
  runners: "u",
  orchestrator: "o",
  notifications: "n",
  journal: "j",
  rules: "l",
  configuration: "c",
  docs: "d",
};

export const actions: Action[] = [
  ...sections.map((screen): Action => `go:${screen}`),
  "palette",
  "workspace-new",
  "task-new",
  "help",
  "context-help",
];

export const defaultKeys = Object.fromEntries([
  ...sections.map((screen) => [`go:${screen}`, letters[screen]]),
  ["palette", "/"],
  ["workspace-new", "n"],
  ["task-new", "t"],
  ["help", "?"],
  ["context-help", "h"],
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
