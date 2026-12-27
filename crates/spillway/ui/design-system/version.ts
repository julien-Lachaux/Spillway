import { isDeepStrictEqual } from "node:util";

import { entryOf, historyOf } from "./changelog.ts";
import type { Component } from "./components.ts";
import { flatten, versionOf, type FlatToken } from "./tokens.ts";

/** The design system at some point: its tokens, with its version, and its components. */
export interface Release {
  tokens: Record<string, unknown>;
  components: ReadonlyMap<string, Component>;
}

const LEVELS = ["major", "minor", "patch"] as const;
type Level = (typeof LEVELS)[number];

function numbers(version: string): number[] {
  const found = /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/.exec(version);
  if (!found) throw new Error(`${version} is not a version: major.minor.patch`);
  return found.slice(1).map(Number);
}

/** The first number that differs, or undefined for the same version; throws when it goes back. */
function step(before: string, after: string): Level | undefined {
  const [old, now] = [numbers(before), numbers(after)];
  const i = old.findIndex((n, at) => n !== now[at]);
  if (i === -1) return undefined;
  if (now[i]! < old[i]!) throw new Error(`the version goes back, from ${before} to ${after}`);
  return LEVELS[i];
}

/** What changed between two sources, and the smallest step of the version that it asks for. */
export function changes(before: Release, after: Release): { level: Level; what: string }[] {
  const byPath = ({ tokens }: Release) => new Map(flatten(tokens).map((t) => [t.path, t]));
  const [old, now] = [byPath(before), byPath(after)];
  const found: { level: Level; what: string }[] = [];
  for (const [path, token] of old) {
    const next = now.get(path);
    if (!next) found.push({ level: "major", what: `${path} is removed or renamed` });
    else if (broken(token, next)) {
      found.push({ level: "major", what: `${path} changes its type or its name in CSS` });
    } else if (!isDeepStrictEqual(token, next)) {
      found.push({ level: "patch", what: `${path} is adjusted` });
    }
  }
  for (const path of now.keys()) {
    if (!old.has(path)) found.push({ level: "minor", what: `${path} is added` });
  }
  for (const [name, component] of before.components) {
    const next = after.components.get(name);
    if (!next) found.push({ level: "major", what: `${name} is removed or renamed` });
    else if (!isDeepStrictEqual(component, next)) {
      found.push({ level: "patch", what: `${name} is adjusted` });
    }
  }
  for (const name of after.components.keys()) {
    if (!before.components.has(name)) found.push({ level: "minor", what: `${name} is added` });
  }
  return found;
}

/** Whether what uses the token has to change with it. */
const broken = (before: FlatToken, after: FlatToken) =>
  before.type !== after.type ||
  (before.extension.css !== null && before.extension.css !== after.extension.css);

/** What is wrong with the versions of `after`; `before` is undefined when there was nothing. */
export function versionProblems(
  before: Release | undefined,
  after: Release,
  changelog: string,
): string[] {
  const problems: string[] = [];
  const attempt = (check: () => void) => {
    try {
      check();
    } catch (error) {
      problems.push((error as Error).message);
    }
  };

  const version = versionOf(after.tokens);
  attempt(() => {
    numbers(version);
    if (!before) return;
    const old = versionOf(before.tokens);
    const made = step(old, version);
    // A greater step covers a smaller one.
    const reached = made === undefined ? LEVELS.length : LEVELS.indexOf(made);
    for (const { level, what } of changes(before, after)) {
      if (LEVELS.indexOf(level) < reached) {
        problems.push(`${what}: a ${level} version is needed after ${old}, not ${version}`);
      }
    }
  });
  if (!entryOf(changelog, version)) {
    problems.push(`CHANGELOG.md says nothing of the version ${version}`);
  }

  for (const [name, component] of after.components) {
    const old = before?.components.get(name);
    attempt(() => {
      numbers(component.version);
      if (!old) return;
      const same = step(old.version, component.version) === undefined;
      if (same && old.content !== component.content) {
        problems.push(`${name} changed: it needs a version after ${old.version}`);
      }
    });
    if (!historyOf(changelog, name).some((change) => change.version === component.version)) {
      problems.push(`CHANGELOG.md has no line "- ${name} ${component.version}: <what changed>"`);
    }
  }
  return problems;
}
