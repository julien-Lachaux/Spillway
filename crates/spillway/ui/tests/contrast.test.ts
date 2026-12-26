import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

const css = readFileSync("src/theme.css", "utf8");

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
  [...css.matchAll(/--color-([a-z-]+):\s*(#[0-9a-f]{6});/g)].map((m) => [m[1]!, m[2]!]),
);
const token = (name: string) => tokens.get(name)!;

describe("WCAG AA contrast", () => {
  it("measures as the standard does", () => {
    expect(ratio("#000000", "#ffffff")).toBeCloseTo(21);
    expect(ratio("#777777", "#ffffff")).toBeCloseTo(4.48, 2);
  });

  it("uses no colour outside the tokens", () => {
    const rules = css.replace(/--color-[a-z-]+:\s*#[0-9a-f]{6};/g, "");
    expect(rules).not.toMatch(/#[0-9a-f]{3,8}\b|rgb|hsl/);
  });

  const texts = ["text", "muted", "faint", "accent", "ok", "warning", "danger", "info"];
  for (const background of ["chrome", "bg", "surface", "raised"]) {
    for (const text of texts) {
      it(`${text} on ${background}: 4.5 at least, as text`, () => {
        expect(ratio(token(text), token(background))).toBeGreaterThanOrEqual(4.5);
      });
    }
    it(`borders and focus on ${background}: 3 at least`, () => {
      for (const part of ["border", "accent"]) {
        expect(ratio(token(part), token(background))).toBeGreaterThanOrEqual(3);
      }
    });
  }

  it("keeps text readable on the tint of the current entry", () => {
    for (const text of ["text", "muted", "accent"]) {
      expect(ratio(token(text), token("accent-bg"))).toBeGreaterThanOrEqual(4.5);
    }
  });

  it("keeps a primary button readable, at rest and hovered", () => {
    for (const background of ["primary", "primary-hover"]) {
      expect(ratio(token("accent"), token(background))).toBeGreaterThanOrEqual(4.5);
    }
  });

  it("keeps text readable on a hovered button", () => {
    for (const text of ["text", "accent", "danger"]) {
      expect(ratio(token(text), token("track"))).toBeGreaterThanOrEqual(4.5);
    }
  });

  it("keeps a gauge fill visible on its track", () => {
    for (const fill of ["accent", "warning"]) {
      expect(ratio(token(fill), token("track"))).toBeGreaterThanOrEqual(3);
    }
  });
});
