import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";

const tokensCss = readFileSync("src/tokens.css", "utf8");

/** Relative luminance of `#rrggbb` (WCAG 2.1). */
function luminance(colour: string): number {
  const [r, g, b] = [1, 3, 5].map((i) => {
    const c = parseInt(colour.slice(i, i + 2), 16) / 255;
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r! + 0.7152 * g! + 0.0722 * b!;
}

function ratio(a: string, b: string): number {
  const [light, dark] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (light! + 0.05) / (dark! + 0.05);
}

const tokens = new Map(
  [...tokensCss.matchAll(/--color-([a-z-]+):\s*([^;]+);/g)].map((m) => [m[1]!, m[2]!]),
);

/** The colour of a token, a tint laid over `under`. */
function token(name: string, under = "bg"): string {
  const value = tokens.get(name);
  if (value === undefined) throw new Error(`no token --color-${name}`);
  if (/^#[0-9a-f]{6}$/.test(value)) return value;
  const mix = /^color-mix\(in srgb, var\(--color-([a-z-]+)\) (\d+)%, (?:transparent|var\(--color-([a-z-]+)\))\)$/.exec(value);
  if (!mix) throw new Error(`--color-${name}: ${value} is neither a colour nor a tint`);
  const [over, below, share] = [token(mix[1]!), token(mix[3] ?? under), Number(mix[2]) / 100];
  const channel = (i: number) =>
    Math.round(parseInt(over.slice(i, i + 2), 16) * share + parseInt(below.slice(i, i + 2), 16) * (1 - share));
  return `#${[1, 3, 5].map((i) => channel(i).toString(16).padStart(2, "0")).join("")}`;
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
    expect([...new Set([...used].map((m) => m[1]!))].filter((name) => !tokens.has(name))).toEqual([]);
  });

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
