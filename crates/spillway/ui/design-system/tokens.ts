/** The part of the Design Tokens format 2025.10 (DTCG) that `spillway.tokens.json` uses. */

export interface Colour {
  colorSpace: "srgb";
  components: [number, number, number];
  alpha?: number;
  hex: string;
}

export interface Dimension {
  value: number;
  unit: "px" | "rem";
}

export interface ShadowLayer {
  color: Colour;
  offsetX: Dimension;
  offsetY: Dimension;
  blur: Dimension;
  spread: Dimension;
}

export interface TextStyle {
  fontFamily: string | string[];
  fontSize: Dimension;
  fontWeight: number;
  letterSpacing: Dimension;
  lineHeight: number;
}

/** What Spillway adds to a token, under the `spillway` key of `$extensions`. */
export interface TokenExtension {
  /** What it is for, in French: `$description` says it in English. */
  fr: string;
  /** Its custom property in tokens.css, or null when no rule of the application reads it. */
  css: string | null;
  /** The main colour that has to be chosen for this value to replace that of the same name in CSS. */
  main?: string;
  /** A shadow drawn in the colour of the element that lights up, `--glow`: the main one by default. */
  glow?: boolean;
  /** A shadow that follows the outline of a picture: a `filter`, not a `box-shadow`. */
  filter?: boolean;
}

export interface FlatToken {
  /** Its group and its name, such as `color.brand`. */
  path: string;
  type: string;
  value: unknown;
  description: string | undefined;
  extension: TokenExtension;
}

type Json = Record<string, unknown>;

const isObject = (value: unknown): value is Json =>
  typeof value === "object" && value !== null && !Array.isArray(value);

const extensionOf = (node: Json): Json => {
  const all = node["$extensions"];
  const own = isObject(all) ? all["spillway"] : undefined;
  return isObject(own) ? own : {};
};

/** Every token of a source, in its order; a token without a type takes that of its group. */
export function flatten(source: Json): FlatToken[] {
  const found: FlatToken[] = [];
  const visit = (node: Json, path: string[], inherited: string) => {
    const type = typeof node["$type"] === "string" ? node["$type"] : inherited;
    if ("$value" in node) {
      const description = node["$description"];
      found.push({
        path: path.join("."),
        type,
        value: node["$value"],
        description: typeof description === "string" ? description : undefined,
        extension: extensionOf(node) as unknown as TokenExtension,
      });
      return;
    }
    for (const [name, child] of Object.entries(node)) {
      if (!name.startsWith("$") && isObject(child)) visit(child, [...path, name], type);
    }
  };
  visit(source, [], "");
  return found;
}

/** The version of the design system that a source declares. */
export function versionOf(source: Json): string {
  const version = extensionOf(source)["version"];
  if (typeof version !== "string") throw new Error("the tokens declare no version");
  return version;
}

/** The main colours that can be chosen, the default first. */
export const mainColours = (tokens: FlatToken[]): string[] => [
  ...new Set(["pink", ...tokens.flatMap(({ extension }) => extension.main ?? [])]),
];
