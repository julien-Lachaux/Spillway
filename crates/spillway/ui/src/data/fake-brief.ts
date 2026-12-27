// The brief of the fake client: a rough stand-in for `spillway::brief`, enough to try the screen.
// The core checks an answer against the whole schema; this knows a handful of its fields.
import { CommandFailure } from "../failure";
import { agentText } from "../strings";
import type { BriefContent, BriefPoint, BriefReading, DefinitionStatus, PausedBrief, PullRequest } from "./types";

const TBD = "to-be-decided";
const PROMPT = `# Describe a project for Spillway

Describe the software project of the starting prompt, given with this message, as one JSON object.
State facts only. When it does not say, write "${TBD}" or add an open question. Never write a secret.
`;

type Tree = Record<string, unknown>;
const isTree = (value: unknown): value is Tree => typeof value === "object" && value !== null && !Array.isArray(value);
const at = (tree: Tree, pointer: string): unknown =>
  pointer.slice(1).split("/").reduce<unknown>((found, name) => (isTree(found) ? found[name] : undefined), tree);

/** By pointer, how the answer to a point is read. */
const FIELDS: Record<string, BriefPoint["kind"]> = {
  "/languages": "list",
  "/project/surfaces": "list",
  "/workspace/up": "command",
  "/tests/unit/command": "command",
  "/tests/e2e/tool": "text",
  "/tests/e2e/command": "command",
};

function suspicious(text: string): number[] {
  return text.split("\n").flatMap((line, index) => (/ghp_|github_pat_|AKIA|(password|secret|token)=\S/i.test(line) ? [index + 1] : []));
}

/** The answer as a tree, or what is wrong with it. */
function check(answer: string): { tree: Tree | null; problems: BriefReading["problems"] } {
  const wrong = (code: string, pointer: string, message: string) => ({ severity: "error" as const, code, pointer, message, hint: "" });
  let tree: unknown;
  try {
    tree = JSON.parse(answer.trim().replace(/^```\w*\n([\s\S]*)```$/, "$1"));
  } catch {
    return { tree: null, problems: [wrong("definition_parse_error", "", "invalid JSON at line 1")] };
  }
  if (!isTree(tree)) return { tree: null, problems: [wrong("schema_violation", "", "must be an object (rule: type)")] };
  const problems = [];
  if (tree.schema_version !== 1) problems.push(wrong("schema_violation", "/schema_version", "must be 1 (rule: const)"));
  if (tree.languages !== TBD && !Array.isArray(tree.languages))
    problems.push(wrong("schema_violation", "/languages", `must be a list of strings or "${TBD}" (rule: anyOf)`));
  for (const key of Object.keys(isTree(tree.agents) ? tree.agents : {}))
    if (!(key in agentText)) problems.push(wrong("unknown_agent", `/agents/${key}`, "no such agent in the catalogue"));
  return problems.length ? { tree: null, problems } : { tree, problems };
}

function pointsOf(tree: Tree): BriefPoint[] {
  const fields = Object.entries(FIELDS)
    .filter(([key]) => at(tree, key) === TBD)
    .map(([key, kind]) => ({ key, kind, question: null }));
  const asked = Array.isArray(tree.open_questions) ? (tree.open_questions as { question: string }[]) : [];
  return [...fields, ...asked.map(({ question }) => ({ key: `?${question}`, kind: "question" as const, question }))];
}

function agentsOf(surfaces: unknown): BriefReading["agents"] {
  const list = Array.isArray(surfaces) ? (surfaces as string[]) : null;
  const ui = ["dev-front", "qa-front", "review-accessibility"];
  const back = ["dev-back", "qa-back"];
  return Object.keys(agentText).map((key) => {
    const agent = (active: boolean, reason: string) => ({ key, kind: "agent" as const, active, reason });
    if (!ui.includes(key) && !back.includes(key)) return agent(true, "always");
    if (!list) return agent(true, "surfaces unknown");
    if (ui.includes(key)) return list.includes("ui") ? agent(true, "surfaces includes ui") : agent(false, "surfaces has no ui");
    return list.some((s) => s !== "ui")
      ? agent(true, "surfaces includes service, library or cli")
      : agent(false, "surfaces has no service, library or cli");
  });
}

interface Draft {
  repository: string;
  creation: { environment: string; public: boolean } | null;
  tree: Tree | null;
  content: BriefContent;
}

/** What the fake default branch of a repository holds. */
export interface FakeDefinition {
  tree: Tree | null;
  pending: PullRequest | null;
}

export function fakeBriefs(definitions: Record<string, FakeDefinition>, linked: () => boolean) {
  const drafts = new Map<string, Draft>();
  const empty = (): BriefContent => ({ step: 1, copied: false, idea: "", answer: "", decisions: {} });
  const github = (repository: string): FakeDefinition => {
    if (!linked()) throw new Error("not linked to GitHub");
    return definitions[repository] ?? { tree: { schema_version: 1 }, pending: null };
  };
  const find = (repository: string): Draft => {
    const found = drafts.get(repository);
    if (!found) throw new CommandFailure("invalid_request");
    return found;
  };
  const paused = ({ repository, creation, content }: Draft): PausedBrief | null =>
    creation && { repository, ...creation, step: content.step };

  function reading(draft: Draft): BriefReading {
    const { idea, answer, decisions } = draft.content;
    const lines = suspicious(idea);
    const usable = idea.trim() !== "" && !lines.length;
    const { tree, problems } = draft.tree ? { tree: draft.tree, problems: [] } : answer.trim() ? check(answer) : { tree: null, problems: [] };
    const points = tree ? pointsOf(tree) : [];
    const taken = points.filter(({ key }) => decisions[key]?.value.trim() && !decisions[key].later);
    const refused = taken
      .filter(({ key, kind }) => kind === "command" && /[&|;<>]|\$[A-Za-z_{(]|^\s*[A-Za-z_]\w*=/.test(decisions[key]!.value))
      .map(({ key }) => ({ key, why: "shell_syntax" as const }));
    const list = (key: string) => (taken.some((p) => p.key === key) ? decisions[key]!.value.split(",").map((s) => s.trim()) : null);
    const commands = Object.keys(FIELDS)
      .filter((key) => FIELDS[key] === "command")
      .flatMap((key) => {
        const declared = tree && at(tree, key);
        const words = Array.isArray(declared) ? (declared as string[]) : taken.some((p) => p.key === key) ? decisions[key]!.value.split(" ") : null;
        return words ? [{ key, words }] : [];
      });
    const [first, last] = draft.tree ? [4, 5] : !usable ? [1, 1] : !tree ? [1, 3] : [1, 5];
    return {
      ...draft.content,
      step: Math.min(Math.max(draft.content.step, first!), last!),
      repository: draft.repository,
      creation: paused(draft),
      whole: draft.tree === null,
      kept: !lines.length,
      suspicious: lines,
      prompt: usable ? `${PROMPT}\n## Starting prompt\n\n${idea.trim()}\n` : "",
      problems,
      correction: problems.length
        ? `Your JSON is not valid. Fix only these fields:\n${problems.map((p) => `- ${p.pointer || "/"}: ${p.message}`).join("\n")}\n\nReply with the whole corrected JSON object, and nothing else.\n`
        : null,
      defined: tree !== null,
      points,
      refused,
      left: points.length - (refused.length ? 0 : taken.length),
      agents: tree ? agentsOf(list("/project/surfaces") ?? at(tree, "/project/surfaces")) : [],
      commands,
    };
  }

  return {
    list: (): PausedBrief[] => [...drafts.values()].flatMap((d) => paused(d) ?? []),
    start(repository: string, environment: string, isPublic: boolean): BriefReading {
      const draft = drafts.get(repository) ?? { repository, tree: null, content: empty(), creation: null };
      draft.creation = { environment, public: isPublic };
      drafts.set(repository, draft);
      return reading(draft);
    },
    open(repository: string): BriefReading {
      const known = drafts.get(repository);
      if (known?.creation) return reading(known);
      const draft = { repository, creation: null, content: known?.content ?? empty(), tree: github(repository).tree };
      drafts.set(repository, draft);
      return reading(draft);
    },
    save(repository: string, content: BriefContent): BriefReading {
      const draft = find(repository);
      draft.content = structuredClone(content);
      const read = reading(draft);
      draft.content.step = read.step;
      if (!read.kept) draft.content.idea = "";
      return read;
    },
    drop: (repository: string): void => void drafts.delete(repository),
    /** As the core: refused before the repository is created. */
    created(repository: string, described: boolean): void {
      const draft = drafts.get(repository);
      if (described) {
        const read = reading(find(repository));
        if (!read.defined || read.refused.length) throw new CommandFailure("brief_unfinished");
      }
      if (!described && draft?.content.idea.trim()) draft.creation = null;
      else drafts.delete(repository);
    },
    propose(repository: string): PullRequest {
      const draft = find(repository);
      const on = github(repository);
      if (on.pending) throw new CommandFailure("change_pending");
      const read = reading(draft);
      if (!read.whole && read.left === read.points.length) throw new CommandFailure("nothing_decided");
      drafts.delete(repository);
      const pending = { number: 21, title: "chore: complete the project definition", url: `https://github.com/${repository}/pull/21` };
      definitions[repository] = { ...on, pending };
      return pending;
    },
    status(repository: string): DefinitionStatus {
      const { tree, pending } = github(repository);
      return { defined: tree !== null, left: tree ? pointsOf(tree).length : 0, pending };
    },
  };
}
