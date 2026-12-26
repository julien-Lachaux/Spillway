// The rulesets of a repository as the core compared them: what is shown first, and in which words.
import type { RepositorySettings, Ruleset, RulesetPoint, RulesetState } from "./data/types";
import { rulesetText } from "./strings";

/** `unread`: GitHub could not be asked again, the last reading proves nothing now. */
export type ShownState = RulesetState | "unread";

/** The worst first. */
export const shownStates: ShownState[] = ["off", "missing", "gap", "extra", "unread", "ok"];

export const severityOf: Record<ShownState, "danger" | "warning" | "ok" | "muted"> = {
  off: "danger",
  missing: "danger",
  gap: "warning",
  extra: "muted",
  unread: "muted",
  ok: "ok",
};

export const needsFix = (rule: Ruleset): boolean => ["off", "missing", "gap"].includes(rule.state);

/** Whether the rules listed say what protects the repository: an empty list alone does not. */
export const isCompared = (settings: RepositorySettings): boolean =>
  settings.rulesets === "read" && settings.definition === "read" && settings.declared;

export const worstFirst = (rules: Ruleset[]): Ruleset[] =>
  [...rules].sort((a, b) => shownStates.indexOf(a.state) - shownStates.indexOf(b.state));

/** What differs between two sides of a point. */
export function difference({ field, expected, actual }: RulesetPoint): string {
  if (Array.isArray(expected) && Array.isArray(actual)) {
    const missing = expected.filter((one) => !actual.includes(one));
    const extra = actual.filter((one) => !expected.includes(one));
    if (missing.length + extra.length) return rulesetText.difference(missing, extra);
  }
  return rulesetText.instead(rulesetText.value(field, actual), rulesetText.value(field, expected));
}

/** The points worth a line: a rule on one side only has a target there, which says nothing more. */
export const shownPoints = (rule: Ruleset): RulesetPoint[] =>
  rule.points.filter((p) => p.field !== "target" || (p.expected !== null && p.actual !== null));

/** What is wrong with a rule, in sentences. */
export function summary(rule: Ruleset, offline = false): string[] {
  if (offline) return [rulesetText.meaning("unread"), rulesetText.wasRead(rule.state)];
  const said = [rulesetText.meaning(rule.state)];
  if (rule.state === "gap" || rule.state === "off") {
    for (const point of shownPoints(rule)) {
      if (point.same) continue;
      said.push(`${rulesetText.pointDiffers(rulesetText.point(point.field, rule.target), difference(point))}.`);
    }
  }
  if (rule.inherited) said.push(rulesetText.inherited);
  return said;
}

/** A start for a definition that expects no ruleset, with the two reviews Spillway requires. The branch comes from GitHub. */
export const rulesTemplate = (branch: string): string =>
  `# The two checks of the project's CI that report the reviews.
[github.reviews]
code = "spillway/review-code"
security = "spillway/review-security"

[[github.rules]]
name = "Pull request before merge"
branches = [${JSON.stringify(branch)}]
pull_request = { approvals = 1 }
reviews = true
block_deletion = true
block_force_push = true
`;
