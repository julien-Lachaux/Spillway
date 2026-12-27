// @vitest-environment node
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

import { entryOf, historyOf } from "../design-system/changelog";
import { beginning, rulesOf, type ComponentEntry } from "../design-system/components";
import { flatten } from "../design-system/tokens";

const read = (file: string) => readFileSync(file, "utf8");
const components = JSON.parse(read("design-system/components.json")) as Record<string, ComponentEntry>;
const entries = Object.entries(components);

describe("the rules of a component in the style sheet", () => {
  it.each([
    ["button.primary:hover", ["button", ".primary"]],
    [".card > .pill", [".card"]],
    [":is(.tab, .chip):focus-visible a", [".tab", ".chip"]],
    ["button:not(.ghost)", ["button"]],
    ['input[type="checkbox"]', ["input"]],
    ["::selection", []],
  ])("%s begins with %j", (selector, names) => {
    expect(beginning(selector)).toEqual(names);
  });

  it("are found with what is around them, and without the rules of the others", () => {
    const css = `
      .pill, .chip { color: red; }
      .card .pill { color: blue; }
      @media (max-width: 10px) { .pill { color: green !important; } }`;
    expect(rulesOf(css, [".pill"])).toBe(
      ".pill, .chip\ncolor: red\n\n@media (max-width: 10px)\n.pill\ncolor: green !important",
    );
  });

  it("do not change with a comment or the layout of the file", () => {
    expect(rulesOf("/* a */ .pill{color:red}", [".pill"])).toBe(
      rulesOf(".pill {\n  color: red;\n}", [".pill"]),
    );
  });
});

describe("the changelog", () => {
  const text = "## 1.1.0\n\n- Pill 1.0.1: smaller.\n\n## 1.0.0\n\nFirst.\n- Pill 1.0.0: first.\n";

  it("gives the entry of a version", () => {
    expect(entryOf(text, "1.0.0")).toBe("First.\n- Pill 1.0.0: first.");
    expect(entryOf(text, "1.0")).toBeUndefined();
  });

  it("gives the history of a component, the latest first", () => {
    expect(historyOf(text, "Pill")).toEqual([
      { version: "1.0.1", release: "1.1.0", what: "smaller." },
      { version: "1.0.0", release: "1.0.0", what: "first." },
    ]);
    expect(historyOf(text, "Card")).toEqual([]);
  });
});

describe("the list of components", () => {
  const theme = read("src/theme.css");

  it.each(entries)("%s names files and rules that exist", (_name, { files, selectors }) => {
    expect(files.filter((file) => !existsSync(file))).toEqual([]);
    expect(selectors.filter((selector) => rulesOf(theme, [selector]) === "")).toEqual([]);
    expect(files.length + selectors.length).toBeGreaterThan(0);
  });

  it.each(entries)("%s is described in both languages", (_name, { summary, rules }) => {
    expect(summary.fr && summary.en).toBeTruthy();
    expect(rules.fr.length).toBeGreaterThan(0);
    expect(rules.en).toHaveLength(rules.fr.length);
  });

  it("makes a complex component of others that exist, and a basic one of none", () => {
    for (const [name, { kind, parts }] of entries) {
      expect(parts.filter((part) => !(part in components) || part === name)).toEqual([]);
      expect(parts.length > 0, name).toBe(kind === "complex");
    }
  });

  it("has a story for each, in its group, with its version and its status", () => {
    const stories = readdirSync("stories/components").filter((file) => file.endsWith(".stories.ts"));
    expect(stories.sort()).toEqual(entries.map(([name]) => `${name}.stories.ts`).sort());
    for (const [name, { kind, version, status }] of entries) {
      const story = read(`stories/components/${name}.stories.ts`);
      const group = kind === "basic" ? "Composants basiques" : "Composants complexes";
      expect(story).toContain(`title: "${group}/${name}"`);
      expect(story).toContain(`"v${version}"`);
      expect(story).toContain(`"${status}"`);
    }
  });
});

it("says in both languages what each token is for", () => {
  const source = JSON.parse(read("design-system/spillway.tokens.json")) as Record<string, unknown>;
  const silent = flatten(source).filter(({ extension }) => !("fr" in extension && extension.fr));
  expect(silent.map(({ path }) => path)).toEqual([]);
});
