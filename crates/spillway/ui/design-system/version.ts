import { isDeepStrictEqual } from "node:util";

import { flatten, versionOf, type FlatToken } from "./tokens.ts";

type Source = Record<string, unknown>;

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
export function changes(before: Source, after: Source): { level: Level; what: string }[] {
  const byPath = (source: Source) => new Map(flatten(source).map((token) => [token.path, token]));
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
  return found;
}

/** Whether what uses the token has to change with it. */
const broken = (before: FlatToken, after: FlatToken) =>
  before.type !== after.type ||
  (before.extension.css !== null && before.extension.css !== after.extension.css);

/** What is wrong with the version of `after`; `before` is undefined when there was no source. */
export function versionProblems(
  before: Source | undefined,
  after: Source,
  changelog: string,
): string[] {
  const problems: string[] = [];
  const version = versionOf(after);
  try {
    numbers(version);
    if (before) {
      const old = versionOf(before);
      const made = step(old, version);
      // A greater step covers a smaller one.
      const reached = made === undefined ? LEVELS.length : LEVELS.indexOf(made);
      for (const { level, what } of changes(before, after)) {
        if (LEVELS.indexOf(level) < reached) {
          problems.push(`${what}: a ${level} version is needed after ${old}, not ${version}`);
        }
      }
    }
  } catch (error) {
    problems.push((error as Error).message);
  }
  const lines = changelog.split(/\r?\n/);
  const heading = lines.indexOf(`## ${version}`);
  const next = lines.findIndex((line, i) => i > heading && line.startsWith("## "));
  const entry = lines.slice(heading + 1, next === -1 ? undefined : next);
  if (heading === -1 || entry.every((line) => line.trim() === "")) {
    problems.push(`CHANGELOG.md says nothing of the version ${version}`);
  }
  return problems;
}
