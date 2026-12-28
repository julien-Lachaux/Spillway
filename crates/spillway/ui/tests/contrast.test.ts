import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";

import { distance, ratio } from "../design-system/contrast";
import { accents } from "../src/display";

const tokensCss = readFileSync("src/tokens.css", "utf8");

const declared = (css: string) =>
  new Map([...css.matchAll(/--color-([a-z-]+):\s*([^;]+);/g)].map((m) => [m[1]!, m[2]!]));

/** What a rule of the tokens declares, by its selector. */
function rule(selector: string): Map<string, string> {
  const from = tokensCss.indexOf(`\n${selector} {`);
  if (from === -1) throw new Error(`no rule ${selector}`);
  return declared(tokensCss.slice(from, tokensCss.indexOf("\n}", from)));
}
const base = rule(":root");

/** The colours of the window, once a main colour is chosen. */
function palette(accent: string) {
  const tokens = new Map([...base, ...rule(`[data-accent="${accent}"]`)]);
  /** The colour of a token, a tint laid over `under`. */
  return function token(name: string, under = "bg"): string {
    const value = tokens.get(name);
    if (value === undefined) throw new Error(`no token --color-${name}`);
    if (/^#[0-9a-f]{6}$/.test(value)) return value;
    const mix = /^color-mix\(in srgb, var\(--color-([a-z-]+)\) (\d+)%, (?:transparent|var\(--color-([a-z-]+)\))\)$/.exec(value);
    if (!mix) throw new Error(`--color-${name}: ${value} is neither a colour nor a tint`);
    const [over, below, share] = [token(mix[1]!), token(mix[3] ?? under), Number(mix[2]) / 100];
    const channel = (i: number) =>
      Math.round(parseInt(over.slice(i, i + 2), 16) * share + parseInt(below.slice(i, i + 2), 16) * (1 - share));
    return `#${[1, 3, 5].map((i) => channel(i).toString(16).padStart(2, "0")).join("")}`;
  };
}

/** The style sheets and the style blocks of the view, but for the tokens. */
const styles = readdirSync("src", { recursive: true, encoding: "utf8" })
  .filter((file) => /\.(css|vue)$/.test(file) && file !== "tokens.css")
  .map((file) => {
    const source = readFileSync(join("src", file), "utf8");
    if (file.endsWith(".css")) return [file, source] as const;
    // A colour can also be an attribute of a drawing.
    const blocks = [...source.matchAll(/<style[^>]*>([\s\S]*?)<\/style>/g)].map((m) => m[1]!);
    const drawn = source.match(/\b(?:fill|stroke|color|style|stop-color)="[^"]*"/g) ?? [];
    return [file, [...blocks, ...drawn].join("\n")] as const;
  });

describe("WCAG AA contrast", () => {
  it("measures as the standard does", () => {
    expect(ratio("#000000", "#ffffff")).toBeCloseTo(21);
    expect(ratio("#777777", "#ffffff")).toBeCloseTo(4.48, 2);
  });

  it("writes no colour outside the tokens", () => {
    const named = /(?<![\w-])(?:white|black|red|green|blue|pink|gr[ae]y|orange|yellow|purple)(?![\w-])/;
    const literal = /#[0-9a-f]{3,8}\b|\b(?:rgb|hsl|hwb|lab|lch|oklab|oklch)a?\(/i;
    for (const [file, css] of styles) {
      const rules = css.replace(/\/\*[\s\S]*?\*\//g, "");
      expect(rules, file).not.toMatch(literal);
      expect(rules, file).not.toMatch(named);
    }
  });

  it("knows every colour that is used", () => {
    const used = [...styles.map(([, css]) => css), tokensCss].join("\n").matchAll(/var\(--color-([a-z-]+)/g);
    expect([...new Set([...used].map((m) => m[1]!))].filter((name) => !base.has(name))).toEqual([]);
  });

});

describe.each(accents)("WCAG AA contrast, in %s", (accent) => {
  const token = palette(accent);
  const texts = ["text", "muted", "faint", "accent", "ok", "warning", "danger", "info"];
  for (const background of ["chrome", "bg", "surface", "raised"]) {
    for (const text of texts) {
      it(`${text} on ${background}: 4.5 at least, as text`, () => {
        expect(ratio(token(text), token(background))).toBeGreaterThanOrEqual(4.5);
      });
    }
    it(`borders and focus on ${background}: 3 at least`, () => {
      for (const part of ["border", "brand", "accent"]) {
        expect(ratio(token(part), token(background))).toBeGreaterThanOrEqual(3);
      }
    });
  }

  for (const under of ["chrome", "bg", "surface", "raised"]) {
    it(`keeps what is selected and a primary button readable on ${under}, hovered or not`, () => {
      for (const text of ["text", "muted", "accent"]) {
        expect(ratio(token(text), token("accent-bg", under))).toBeGreaterThanOrEqual(4.5);
      }
      expect(ratio(token("accent"), token("accent-bg-hover", under))).toBeGreaterThanOrEqual(4.5);
    });
  }

  it("keeps text readable on a hovered button", () => {
    for (const text of ["text", "accent"]) {
      expect(ratio(token(text), token("track"))).toBeGreaterThanOrEqual(4.5);
    }
    expect(ratio(token("danger"), token("danger-hover"))).toBeGreaterThanOrEqual(4.5);
  });

  for (const state of ["ok", "warning", "danger", "info"]) {
    it(`keeps a banner and a toast readable: ${state}`, () => {
      const ground = token(`${state}-bg`);
      for (const text of ["text", "muted", "accent"]) {
        expect(ratio(token(text), ground)).toBeGreaterThanOrEqual(4.5);
      }
      // The border, and the cross once lit.
      expect(ratio(token(state), ground)).toBeGreaterThanOrEqual(3);
    });
  }

  it("keeps a gauge fill visible on its track", () => {
    for (const fill of ["accent", "ok", "warning", "danger"]) {
      expect(ratio(token(fill), token("track"))).toBeGreaterThanOrEqual(3);
    }
  });

  it("keeps the knob of a switch visible on its fill", () => {
    expect(ratio(token("accent-ink"), token("accent"))).toBeGreaterThanOrEqual(3);
  });
});

describe("the main colours", () => {
  const states = ["ok", "warning", "danger", "info"];

  it("are those that the tokens declare", () => {
    const found = [...tokensCss.matchAll(/^\[data-accent="([a-z]+)"\]/gm)].map((m) => m[1]);
    expect(found).toEqual([...accents]);
  });

  it("change nothing for the default, which is the pink of the logo", () => {
    for (const [name, value] of rule('[data-accent="pink"]')) expect(value, name).toBe(base.get(name));
    for (const logo of ["favicon", "logotype-on-dark", "logotype-on-light", "symbol-on-dark"]) {
      expect(readFileSync(`src/assets/${logo}.svg`, "utf8"), logo).toContain(`fill="${base.get("brand")}"`);
    }
  });

  it("measures how far apart two colours look", () => {
    expect(distance("#000000", "#ffffff")).toBeCloseTo(100, 1);
    expect(distance("#e3197e", "#e3197e")).toBe(0);
  });

  // The pink and the red of an error, which were told apart from the start, are at 14.
  it.each(accents)("%s is not taken for a state, nor a state for another", (accent) => {
    const token = palette(accent);
    for (const [i, state] of states.entries()) {
      for (const other of ["brand", "accent", ...states.slice(i + 1)]) {
        expect(distance(token(state), token(other)), `${state}, ${other}`).toBeGreaterThanOrEqual(13.5);
      }
    }
  });

  it.each(accents)("%s comes with the ground of each state that it changes", (accent) => {
    const changed = rule(`[data-accent="${accent}"]`);
    for (const state of states) expect(changed.has(`${state}-bg`), state).toBe(changed.has(state));
    expect(changed.has("danger-hover")).toBe(changed.has("danger"));
  });
});
