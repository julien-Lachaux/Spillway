// @vitest-environment node
import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

import { tokensCss } from "../design-system/css";
import { flatten, mainColours, versionOf, type Colour, type ShadowLayer } from "../design-system/tokens";
import { accents } from "../src/display";

const read = (file: string) => readFileSync(file, "utf8");
const source = JSON.parse(read("design-system/spillway.tokens.json")) as Record<string, unknown>;
const tokens = flatten(source);

/** A source of a few tokens, to see what one of them becomes. */
const small = (group: Record<string, unknown>, more: Record<string, unknown> = {}) => ({
  $extensions: { spillway: { version: "3.2.1" } },
  color: {
    $type: "color",
    brand: {
      $value: { colorSpace: "srgb", components: [1, 0, 0.502], hex: "#ff0080" },
      $description: "Pink.",
      $extensions: { spillway: { css: "--color-brand" } },
    },
    ...group,
  },
  ...more,
});
const css = (name: string | null, more = {}) => ({ spillway: { css: name, ...more } });
const px = (value: number) => ({ value, unit: "px" });

describe("the source of the tokens", () => {
  it("is what src/tokens.css was generated from (npm run tokens)", async () => {
    expect(await tokensCss(source)).toBe(read("src/tokens.css"));
  });

  it("holds the main colours of the settings, and puts what each changes in its own group", () => {
    expect(mainColours(tokens)).toEqual([...accents]);
    const names = new Set(tokens.filter(({ extension }) => !extension.main).map(({ extension }) => extension.css));
    for (const { path, extension } of tokens.filter((token) => token.path.startsWith("main."))) {
      expect(path.split(".")[1], path).toBe(extension.main);
      expect(names, path).toContain(extension.css);
    }
  });

  it("describes every token and says what it is in CSS", () => {
    for (const { path, description, extension } of tokens) {
      expect(description, path).toBeTruthy();
      if (extension.css !== null) expect(extension.css, path).toMatch(/^--[a-z0-9-]+$/);
    }
  });

  it("gives each colour the same value twice: its components and its hexadecimal form", () => {
    const colours = tokens.flatMap(({ path, type, value }) => {
      if (type === "color") return [[path, value as Colour] as const];
      if (type !== "shadow") return [];
      return [value as ShadowLayer | ShadowLayer[]].flat().map((l) => [path, l.color] as const);
    });
    expect(colours.length).toBeGreaterThan(0);
    for (const [path, { colorSpace, components, hex }] of colours) {
      expect(colorSpace, path).toBe("srgb");
      const channels = components.map((c) => Math.round(c * 255).toString(16).padStart(2, "0"));
      expect(`#${channels.join("")}`, path).toBe(hex);
    }
  });

  it("draws the halo of each state as the pink one, but for its colour", () => {
    const shape = (name: string) => {
      const layers = tokens.find(({ path }) => path === `shadow.${name}`)!.value as ShadowLayer[];
      return layers.map(({ color, ...lengths }) => ({ ...lengths, alpha: color.alpha }));
    };
    for (const state of ["ok", "warn", "crit", "info"]) {
      expect(shape(`neon-${state}`), state).toEqual(shape("neon"));
    }
  });
});

describe("the generated style sheet", () => {
  it("says its version, and names each token as the design system does", async () => {
    const sheet = await tokensCss(small({}));
    expect(versionOf(small({}))).toBe("3.2.1");
    expect(sheet).toContain("version 3.2.1 of the design system");
    expect(sheet).toContain("  /* brand: Pink. */\n  --color-brand: #ff0080;");
  });

  it("writes a tint and a shadow with the token of their colour", async () => {
    const tint = { colorSpace: "srgb", components: [1, 0, 0.502], alpha: 0.16, hex: "#ff0080" };
    const layer = { color: tint, offsetX: px(0), offsetY: px(8), blur: px(24), spread: px(0) };
    const sheet = await tokensCss(
      small(
        { soft: { $value: tint, $description: "Soft.", $extensions: css("--color-soft") } },
        {
          shadow: {
            $type: "shadow",
            pop: { $value: layer, $description: "Pop.", $extensions: css("--pop") },
            lit: {
              $value: [layer, layer],
              $description: "Lit.",
              $extensions: css("--lit", { glow: true, filter: true }),
            },
          },
        },
      ),
    );
    const mix = (name: string) => `color-mix(in srgb, var(${name}) 16%, transparent)`;
    expect(sheet).toContain(`--color-soft: ${mix("--color-brand")};`);
    expect(sheet).toContain(`--pop: 0 8px 24px ${mix("--color-brand")};`);
    const drawn = `drop-shadow(0 8px 24px ${mix("--glow")})`;
    expect(sheet).toContain(`--lit:\n    ${drawn}\n    ${drawn};`);
  });

  it("writes a text style with the token of its font", async () => {
    const sheet = await tokensCss(
      small(
        {},
        {
          font: {
            $type: "fontFamily",
            ui: {
              $value: ["IBM Plex Sans", "sans-serif"],
              $description: "Text.",
              $extensions: css("--font-ui"),
            },
          },
          type: {
            $type: "typography",
            h1: {
              $value: {
                fontFamily: "{font.ui}",
                fontSize: px(18),
                fontWeight: 600,
                letterSpacing: px(0),
                lineHeight: 1.3,
              },
              $description: "Title.",
              $extensions: css("--type-h1"),
            },
          },
        },
      ),
    );
    expect(sheet).toContain('--font-ui: "IBM Plex Sans", sans-serif;');
    expect(sheet).toContain("--type-h1: 600 18px/1.3 var(--font-ui);");
  });

  it("writes apart what a main colour replaces, and the default beside it", async () => {
    const violet = {
      $value: { colorSpace: "srgb", components: [0.6, 0.302, 1], hex: "#994dff" },
      $description: "Violet.",
      $extensions: css("--color-brand", { main: "violet" }),
    };
    const sheet = await tokensCss(small({}, { main: { $type: "color", violet: { brand: violet } } }));
    expect(sheet.match(/--color-brand: #[0-9a-f]+/g)).toEqual([
      "--color-brand: #ff0080",
      "--color-brand: #ff0080",
      "--color-brand: #994dff",
    ]);
    expect(sheet).toMatch(/\[data-accent="pink"\] \{[^}]*#ff0080;\n\}\n\n\[data-accent="violet"\] \{[^}]*#994dff;\n\}\n$/);
  });

  it("leaves out a token that no rule reads", async () => {
    const value = { colorSpace: "srgb", components: [0, 0, 0], hex: "#000000" };
    const ink = { $value: value, $description: "Ink.", $extensions: css(null) };
    expect(await tokensCss(small({ ink }))).not.toContain("#000000");
  });

  it("refuses a tint of a colour that is no token, and two tokens under one name", async () => {
    const other = { colorSpace: "srgb", components: [0, 0, 1], hex: "#0000ff" };
    const stray = {
      $value: { ...other, alpha: 0.5 },
      $description: "Stray.",
      $extensions: css("--color-stray"),
    };
    await expect(tokensCss(small({ stray }))).rejects.toThrow("#0000ff is the colour of no token");
    const twin = { $value: other, $description: "Twin.", $extensions: css("--color-brand") };
    await expect(tokensCss(small({ twin }))).rejects.toThrow(/collision/);
  });
});
