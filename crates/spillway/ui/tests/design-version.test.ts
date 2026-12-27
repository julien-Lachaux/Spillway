// @vitest-environment node
import { spawnSync } from "node:child_process";
import { cpSync, mkdirSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { versionProblems, type Release } from "../design-system/version";

const token = (value: number, css: string | null = "--a") => ({
  $value: { value, unit: "px" },
  $extensions: { spillway: { css } },
});
const source = (version: string, space: Record<string, unknown>) => ({
  $extensions: { spillway: { version } },
  space: { $type: "dimension", ...space },
});
const changelog = (...versions: string[]) =>
  `# Changelog\n\n${versions.map((v) => `## ${v}\n\nWhat changed.\n`).join("\n")}`;
const base = source("1.2.3", { a: token(4) });
/** Tokens, with components given as a name: [version, content]. */
const release = (
  tokens: Record<string, unknown>,
  components: Record<string, [string, string]> = {},
): Release => ({
  tokens,
  components: new Map(
    Object.entries(components).map(([name, [version, content]]) => [name, { version, content }]),
  ),
});

describe("the version of the design system", () => {
  it.each([
    ["nothing changed", "1.2.3", { a: token(4) }],
    ["a value adjusted", "1.2.4", { a: token(5) }],
    ["a token added", "1.3.0", { a: token(4), b: token(8, "--b") }],
    ["a token removed", "2.0.0", { b: token(4) }],
    ["a small change in a greater step", "2.0.0", { a: token(5) }],
  ])("accepts %s, at %s", (_what, version, space) => {
    expect(versionProblems(release(base), release(source(version, space)), changelog(version))).toEqual([]);
  });

  it.each([
    ["a value adjusted", "1.2.3", { a: token(5) }, "a patch version is needed"],
    ["a token added", "1.2.4", { a: token(4), b: token(8, "--b") }, "a minor version is needed"],
    ["a token renamed", "1.3.0", { b: token(4) }, "a major version is needed"],
    ["another name in CSS", "1.3.0", { a: token(4, "--z") }, "a major version is needed"],
    ["another type", "1.3.0", { a: { ...token(4), $type: "number" } }, "a major version is needed"],
    ["a version that goes back", "1.1.9", { a: token(4) }, "goes back"],
    ["what is no version", "1.3", { a: token(4) }, "is not a version"],
  ])("refuses %s, at %s", (_what, version, space, problem) => {
    const problems = versionProblems(release(base), release(source(version, space)), changelog(version));
    expect(problems).toHaveLength(1);
    expect(problems[0]).toContain(problem);
  });

  it("refuses a version without its entry in the changelog, or with an empty one", () => {
    const next = source("1.2.4", { a: token(5) });
    for (const text of [changelog("1.2.3"), "## 1.2.4\n\n## 1.2.3\n\nWhat changed.\n"]) {
      expect(versionProblems(release(base), release(next), text)).toEqual([
        "CHANGELOG.md says nothing of the version 1.2.4",
      ]);
    }
  });

  it("takes any first version", () => {
    expect(versionProblems(undefined, release(base), changelog("1.2.3"))).toEqual([]);
  });
});

describe("the version of a component", () => {
  const before = release(base, { Button: ["1.0.0", "old"] });
  const after = (version: string, components: Record<string, [string, string]>, ...lines: string[]) =>
    versionProblems(
      before,
      release(source(version, { a: token(4) }), components),
      `## ${version}\n\nWhat changed.\n\n${lines.map((line) => `- ${line}\n`).join("")}`,
    );

  it("accepts a change with its version, its line, and a version of the design system", () => {
    expect(after("1.2.4", { Button: ["1.0.1", "new"] }, "Button 1.0.1: smaller.")).toEqual([]);
    expect(after("1.2.3", { Button: ["1.0.0", "old"] }, "Button 1.0.0: first version.")).toEqual([]);
  });

  it("refuses a change that keeps the version of the component", () => {
    expect(after("1.2.4", { Button: ["1.0.0", "new"] }, "Button 1.0.0: first version.")).toEqual([
      "Button changed: it needs a version after 1.0.0",
    ]);
  });

  it("refuses a version without its line in the changelog", () => {
    expect(after("1.2.4", { Button: ["1.0.1", "new"] })).toEqual([
      'CHANGELOG.md has no line "- Button 1.0.1: <what changed>"',
    ]);
  });

  it("refuses a component that changes, comes or goes in the same version of the design system", () => {
    const line = "Button 1.0.0: first version.";
    expect(after("1.2.3", { Button: ["1.0.1", "new"] }, "Button 1.0.1: smaller.")).toEqual([
      "Button is adjusted: a patch version is needed after 1.2.3, not 1.2.3",
    ]);
    expect(
      after("1.2.4", { Button: ["1.0.0", "old"], Pill: ["1.0.0", "x"] }, line, "Pill 1.0.0: first."),
    ).toEqual(["Pill is added: a minor version is needed after 1.2.3, not 1.2.4"]);
    expect(after("1.3.0", {})).toEqual([
      "Button is removed or renamed: a major version is needed after 1.2.3, not 1.3.0",
    ]);
  });
});

describe("the check that CI runs", () => {
  let folder = "";
  const write = (file: string, content: unknown) => {
    mkdirSync(dirname(join(folder, file)), { recursive: true });
    writeFileSync(join(folder, file), typeof content === "string" ? content : JSON.stringify(content));
  };
  /** The folder of a view, with one component. */
  const view = (name: string, tokens: unknown, css: string, version = "1.0.0") => {
    write(`${name}/design-system/spillway.tokens.json`, tokens);
    write(`${name}/design-system/components.json`, {
      Pill: { version, files: ["src/Pill.vue"], selectors: [".pill"] },
    });
    write(`${name}/src/theme.css`, css);
    write(`${name}/src/Pill.vue`, "<template><b /></template>");
    return join(folder, name);
  };
  const check = (...args: string[]) =>
    spawnSync(process.execPath, [join(folder, "after/design-system/check-version.ts"), ...args], {
      encoding: "utf8",
    });
  const css = ".pill { color: red; }";

  beforeEach(() => {
    folder = mkdtempSync(join(tmpdir(), "design-version-"));
    const after = view("after", base, css);
    for (const file of ["check-version", "version", "tokens", "components", "changelog"]) {
      cpSync(`design-system/${file}.ts`, join(after, `design-system/${file}.ts`));
    }
    symlinkSync(resolve("node_modules"), join(folder, "node_modules"));
    write("after/package.json", { type: "module" });
    write("after/design-system/CHANGELOG.md", `${changelog("1.2.3")}\n- Pill 1.0.0: first version.\n`);
  });
  afterEach(() => rmSync(folder, { recursive: true, force: true }));

  it("compares the view with the one before the change", () => {
    expect(check(view("before", base, css)).status).toBe(0);
    const tokens = check(view("before", source("1.2.3", { a: token(5) }), css));
    expect(tokens.status).toBe(1);
    expect(tokens.stderr).toContain("space.a is adjusted: a patch version is needed after 1.2.3");
    const component = check(view("before", base, ".pill { color: blue; }"));
    expect(component.status).toBe(1);
    expect(component.stderr).toContain("Pill changed: it needs a version after 1.0.0");
  });

  it("accepts the first design system, and the first list of components", () => {
    expect(check().status).toBe(0);
    const before = view("before", source("1.1.0", { a: token(4) }), css);
    rmSync(join(before, "design-system/components.json"));
    // A list that begins is a minor step.
    expect(check(before).stderr).toBe("");
  });

  it("fails on a folder that cannot be read", () => {
    expect(check(join(folder, "missing")).status).not.toBe(0);
  });
});
