import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";

import { afterEach, beforeEach, describe, expect, it } from "vitest";

import {
  allowed,
  standardLibrary,
  textsIn,
  textsOf,
  type Package,
} from "../../../../scripts/release/licences.ts";

const licence = (holder: string) => `Copyright ${holder}\n${"Permission is granted. ".repeat(30)}`.trim();

describe("the third-party licences of a release", () => {
  let dir = "";
  beforeEach(() => {
    dir = mkdtempSync(join(tmpdir(), "licences-"));
  });
  afterEach(() => rmSync(dir, { recursive: true }));

  const write = (file: string, text: string) => {
    mkdirSync(dirname(join(dir, file)), { recursive: true });
    writeFileSync(join(dir, file), text);
  };
  const known = (name: string, repository: string | null, declared = "MIT"): Package => {
    mkdirSync(join(dir, name), { recursive: true });
    return { name, version: "1.0.0", licence: declared, repository, url: "", dir: join(dir, name) };
  };

  it("reads every licence and notice of a package, not its sources", () => {
    write("a/LICENSE-MIT", licence("a").replaceAll("\n", "\r\n"));
    write("a/src/tables/LICENSE-UNICODE", licence("unicode"));
    write("a/NOTICE", "short notice");
    write("a/src/license.rs", licence("code"));
    write("a/vendor/c/COPYING", licence("vendored"));
    expect(textsIn(join(dir, "a"))).toEqual([licence("a"), "short notice", licence("unicode")]);
  });

  it("does not take the name of another file for a licence", () => {
    write("a/LICENSE", "../LICENSE");
    expect(textsIn(join(dir, "a"))).toEqual([]);
  });

  it("falls back to the same repository, then to the text kept here, else finds nothing", () => {
    const [a, b, c, d] = [known("a", "r"), known("b", "r"), known("c", null), known("d", "r", "ISC")];
    write("a/LICENSE", licence("a"));
    write("extra/c.txt", licence("c"));
    const texts = (p: Package) => textsOf(p, [a, b, c, d], join(dir, "extra"));
    expect(texts(b)).toEqual([licence("a")]);
    expect(texts(c)).toEqual([licence("c")]);
    expect(texts(d)).toEqual([]);
  });

  it("reads SPDX expressions", () => {
    expect(allowed("MIT", ["MIT"])).toBe(true);
    expect(allowed("(GPL-3.0-only OR MIT)", ["MIT"])).toBe(true);
    expect(allowed("MIT AND GPL-3.0-only", ["MIT"])).toBe(false);
    expect(allowed("none declared", ["MIT"])).toBe(false);
  });

  it("turns the page of the standard library into text, its licences apart", () => {
    const page = '<h1>x</h1><h2 id="short-version">Short</h2>\n\n<p>By &#60;a@b&#62;</p>\n<pre>It&#39;s <b>MIT</b></pre>';
    const found: string[] = [];
    const text = standardLibrary(page, (one) => `Text ${found.push(one)}`);
    expect(text).toBe("Short\nBy <a@b>\nText 1");
    expect(found).toEqual(["It's MIT"]);
  });
});
