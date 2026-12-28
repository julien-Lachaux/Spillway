import StyleDictionary from "style-dictionary";
import type { TransformedToken } from "style-dictionary/types";

import {
  flatten,
  versionOf,
  type Colour,
  type Dimension,
  type ShadowLayer,
  type TextStyle,
  type TokenExtension,
} from "./tokens.ts";

const extension = (token: TransformedToken) =>
  token.$extensions?.["spillway"] as TokenExtension | undefined;

const percent = (share: number) => `${Number((share * 100).toFixed(2))}%`;
const dimension = ({ value, unit }: Dimension) => (value === 0 ? "0" : `${value}${unit}`);
const family = (names: string[]) =>
  names.map((name) => (/^[a-z-]+$/i.test(name) ? name : `"${name}"`)).join(", ");

const sameColour = (a: Colour, b: Colour) => a.components.every((c, i) => c === b.components[i]);

/** Writes the values as CSS, each colour of a tint or of a shadow by the token it comes from. */
class Writer {
  private readonly tokens: TransformedToken[];

  constructor(tokens: TransformedToken[]) {
    this.tokens = tokens;
  }

  /** `var()` of the opaque token that has this colour: a colour is written once. */
  private colourName(colour: Colour, user: TransformedToken): string {
    const found = this.tokens.find((token) => {
      const value = token.$value as Colour;
      if (extension(token)?.main !== extension(user)?.main) return false;
      return token.$type === "color" && value.alpha === undefined && sameColour(value, colour);
    });
    const name = found && extension(found)?.css;
    if (!name) throw new Error(`${user.path.join(".")}: ${colour.hex} is the colour of no token`);
    return `var(${name})`;
  }

  private tint(name: string, alpha = 1): string {
    return alpha === 1 ? name : `color-mix(in srgb, ${name} ${percent(alpha)}, transparent)`;
  }

  private shadow(token: TransformedToken): string {
    const { glow = false, filter = false } = extension(token) ?? {};
    const layers = [token.$value as ShadowLayer | ShadowLayer[]].flat().map((layer) => {
      const name = glow ? "var(--glow)" : this.colourName(layer.color, token);
      const lengths = [layer.offsetX, layer.offsetY, layer.blur];
      if (layer.spread.value !== 0) {
        if (filter) throw new Error(`${token.path.join(".")}: a filter has no spread`);
        lengths.push(layer.spread);
      }
      const drawn = `${lengths.map(dimension).join(" ")} ${this.tint(name, layer.color.alpha)}`;
      return filter ? `drop-shadow(${drawn})` : drawn;
    });
    return layers.length === 1 ? layers[0]! : `\n    ${layers.join(filter ? "\n    " : ",\n    ")}`;
  }

  private textStyle(token: TransformedToken): string {
    const style = token.$value as TextStyle;
    // The letter spacing is no part of the `font` shorthand.
    const reference = (token.original.$value as TextStyle).fontFamily;
    const name = typeof reference === "string" ? /^\{(.+)\}$/.exec(reference)?.[1] : undefined;
    const font = this.tokens.find((candidate) => candidate.path.join(".") === name);
    const css = font && extension(font)?.css;
    if (!css) throw new Error(`${token.path.join(".")}: its font is not a token`);
    return `${style.fontWeight} ${dimension(style.fontSize)}/${style.lineHeight} var(${css})`;
  }

  value(token: TransformedToken): string {
    switch (token.$type) {
      case "color": {
        const colour = token.$value as Colour;
        return colour.alpha === undefined
          ? colour.hex
          : this.tint(this.colourName(colour, token), colour.alpha);
      }
      case "dimension":
        return dimension(token.$value as Dimension);
      case "fontFamily":
        return family(token.$value as string[]);
      case "shadow":
        return this.shadow(token);
      case "typography":
        return this.textStyle(token);
      default:
        throw new Error(`${token.path.join(".")}: no CSS for the type ${token.$type}`);
    }
  }

  /** The declaration, under the name of the token in the design system and what it is for. */
  declaration(token: TransformedToken): string {
    const value = this.value(token);
    const gap = value.startsWith("\n") ? "" : " ";
    const comment = `  /* ${token.path.at(-1)}: ${token.$description} */`;
    return `${comment}\n  ${extension(token)!.css}:${gap}${value};`;
  }
}

/** What lights up does so in its own colour. */
const GLOWS = `/* What lights up does so in its own colour: the main one, unless told otherwise here. \`--glow\` is the
   halo, \`--glow-core\` the picture inside it. */
:root {
  --glow: var(--color-brand);
  --glow-core: var(--color-neon);
}

.danger {
  --glow: var(--color-danger);
  --glow-core: var(--color-danger);
}

.toast {
  --glow: var(--color-info);
  --glow-core: var(--color-info);
}

.toast[data-kind="ok"] {
  --glow: var(--color-ok);
  --glow-core: var(--color-ok);
}

.toast[data-kind="error"] {
  --glow: var(--color-danger);
  --glow-core: var(--color-danger);
}`;

const MAINS =
  "/* The main colour, chosen on the root. A state too close to it gives way. The logo stays pink. */";

/** The style sheet of a source of tokens (src/tokens.css), built by Style Dictionary. */
export async function tokensCss(source: Record<string, unknown>): Promise<string> {
  const version = versionOf(source);
  // Style Dictionary sorts nothing, but its groups are read by type: the order is the source's.
  const order = new Map(flatten(source).map(({ path }, i) => [path, i]));
  const dictionary = new StyleDictionary({
    tokens: structuredClone(source) as never,
    log: { verbosity: "verbose", warnings: "error" },
    hooks: {
      transforms: {
        // The name in CSS: two tokens under the same one, for the same main colour, are refused.
        "spillway/name": {
          type: "name",
          transform: (token) => {
            const { css, main } = extension(token) ?? {};
            return css ? [css, main].filter(Boolean).join(" ") : token.path.join(".");
          },
        },
      },
      formats: {
        "spillway/css": ({ dictionary: { allTokens } }) => {
          const writer = new Writer(allTokens);
          const place = (token: TransformedToken) => order.get(token.path.join("."))!;
          const written = allTokens
            .filter((token) => extension(token)?.css)
            .sort((a, b) => place(a) - place(b));
          const block = (tokens: TransformedToken[]) =>
            tokens.map((token) => writer.declaration(token)).join("\n");
          const mainOf = (token: TransformedToken) => extension(token)?.main;
          const plain = written.filter((token) => !mainOf(token));
          const glowing = plain.filter((token) => extension(token)?.glow);
          const others = written.filter(mainOf);
          const replaced = new Set(others.map((token) => extension(token)!.css));
          const chosen = (main: string, tokens: TransformedToken[]) =>
            `[data-accent="${main}"] {\n${block(tokens)}\n}`;
          const mains = [...new Set(others.map((token) => mainOf(token)!))].map((main) =>
            chosen(main, others.filter((token) => mainOf(token) === main)),
          );
          // The default too: it can be shown in a window of another colour.
          mains.unshift(chosen("pink", plain.filter((token) => replaced.has(extension(token)!.css))));
          return `/* Generated from design-system/spillway.tokens.json, version ${version} of the design system: do not
   edit, run \`npm run tokens\`. The only place where a colour is written. */
:root {
${block(plain.filter((token) => !glowing.includes(token)))}
}

${GLOWS}

/* Written once, for each place that sets \`--glow\`: a custom property is computed where it is
   declared, so a halo inherited from the root would keep the main colour. */
:root,
.danger,
.toast {
${block(glowing)}
}
${others.length === 0 ? "" : `\n${MAINS}\n${mains.join("\n\n")}\n`}`;
        },
      },
    },
    platforms: {
      css: {
        transforms: ["spillway/name"],
        files: [{ destination: "tokens.css", format: "spillway/css" }],
      },
    },
  });
  const [file] = await dictionary.formatPlatform("css");
  return file!.output as string;
}
