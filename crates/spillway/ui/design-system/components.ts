import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";

import postcss, { type Rule } from "postcss";

/** What `components.json` says of a component. */
export interface ComponentEntry {
  kind: "basic" | "complex";
  version: string;
  status: "stable" | "experimental" | "deprecated";
  /** The basic components it is made of. */
  parts: string[];
  /** Its Vue files, from the folder of the view. */
  files: string[];
  /** Its rules in theme.css: those whose selectors begin with one of these elements or classes. */
  selectors: string[];
  summary: { fr: string; en: string };
  rules: { fr: string[]; en: string[] };
}

export interface Component {
  version: string;
  /** All that it is made of, to see whether it changed. */
  content: string;
}

/** The elements and classes of what a selector begins with, up to its first space or combinator. */
export function beginning(selector: string): string[] {
  const plain = selector.replace(/\[[^\]]*\]/g, "");
  let depth = 0;
  let end = 0;
  for (; end < plain.length; end++) {
    if (plain[end] === "(") depth++;
    else if (plain[end] === ")") depth--;
    else if (depth === 0 && /[\s>+~]/.test(plain[end]!)) break;
  }
  // What `:not()` leaves out is not what the rule is about.
  const first = plain.slice(0, end).replace(/:not\([^)]*\)/g, "");
  return first.match(/\.[a-z][\w-]*|(?<![:\w.-])[a-z][\w-]*/gi) ?? [];
}

/** The rules of a style sheet that belong to some elements and classes, as text. */
export function rulesOf(css: string, selectors: string[]): string {
  const found: string[] = [];
  postcss.parse(css).walkRules((rule: Rule) => {
    if (!rule.selectors.some((s) => beginning(s).some((name) => selectors.includes(name)))) return;
    const around: string[] = [];
    for (let up = rule.parent; up?.type === "atrule"; up = up.parent as typeof up) {
      if ("params" in up) around.unshift(`@${up.name} ${up.params}`);
    }
    const lines: string[] = [];
    rule.walkDecls((d) => {
      lines.push(`${d.prop}: ${d.value}${d.important ? " !important" : ""}`);
    });
    found.push([...around, rule.selectors.join(", "), ...lines].join("\n").replace(/[ \t]+/g, " "));
  });
  return found.join("\n\n");
}

/** The components of a folder of the view; none before there was a list of them. */
export function componentsOf(view: string): Map<string, Component> {
  const list = join(view, "design-system/components.json");
  if (!existsSync(list)) return new Map();
  const entries = JSON.parse(readFileSync(list, "utf8")) as Record<string, ComponentEntry>;
  const theme = readFileSync(join(view, "src/theme.css"), "utf8");
  return new Map(
    Object.entries(entries).map(([name, { version, files, selectors }]) => {
      const sources = files.map((file) => readFileSync(join(view, file), "utf8"));
      return [name, { version, content: [rulesOf(theme, selectors), ...sources].join("\n\n") }];
    }),
  );
}
