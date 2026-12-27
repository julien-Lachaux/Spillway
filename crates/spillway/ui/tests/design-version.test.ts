// @vitest-environment node
import { spawnSync } from "node:child_process";
import { cpSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { versionProblems } from "../design-system/version";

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

describe("the version of the design system", () => {
  it.each([
    ["nothing changed", "1.2.3", { a: token(4) }],
    ["a value adjusted", "1.2.4", { a: token(5) }],
    ["a token added", "1.3.0", { a: token(4), b: token(8, "--b") }],
    ["a token removed", "2.0.0", { b: token(4) }],
    ["a small change in a greater step", "2.0.0", { a: token(5) }],
  ])("accepts %s, at %s", (_what, version, space) => {
    expect(versionProblems(base, source(version, space), changelog(version))).toEqual([]);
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
    const problems = versionProblems(base, source(version, space), changelog(version));
    expect(problems).toHaveLength(1);
    expect(problems[0]).toContain(problem);
  });

  it("refuses a version without its entry in the changelog, or with an empty one", () => {
    const next = source("1.2.4", { a: token(5) });
    for (const text of [changelog("1.2.3"), "## 1.2.4\n\n## 1.2.3\n\nWhat changed.\n"]) {
      expect(versionProblems(base, next, text)).toEqual([
        "CHANGELOG.md says nothing of the version 1.2.4",
      ]);
    }
  });

  it("takes any first version", () => {
    expect(versionProblems(undefined, base, changelog("1.2.3"))).toEqual([]);
  });
});

describe("the check that CI runs", () => {
  let folder = "";
  const write = (file: string, content: unknown) => {
    writeFileSync(join(folder, file), typeof content === "string" ? content : JSON.stringify(content));
    return join(folder, file);
  };
  const check = (...args: string[]) =>
    spawnSync(process.execPath, [join(folder, "check-version.ts"), ...args], { encoding: "utf8" });

  beforeEach(() => {
    folder = mkdtempSync(join(tmpdir(), "design-version-"));
    for (const file of ["check-version.ts", "version.ts", "tokens.ts"]) {
      cpSync(join("design-system", file), join(folder, file));
    }
    write("package.json", { type: "module" });
    write("spillway.tokens.json", base);
    write("CHANGELOG.md", changelog("1.2.3"));
  });
  afterEach(() => rmSync(folder, { recursive: true, force: true }));

  it("compares the tokens with those before the change", () => {
    expect(check(write("before.json", base)).status).toBe(0);
    const refused = check(write("before.json", source("1.2.3", { a: token(5) })));
    expect(refused.status).toBe(1);
    expect(refused.stderr).toContain("space.a is adjusted: a patch version is needed after 1.2.3");
  });

  it("accepts the first tokens, and fails on a file that cannot be read", () => {
    expect(check().status).toBe(0);
    expect(check(join(folder, "missing.json")).status).not.toBe(0);
  });
});
