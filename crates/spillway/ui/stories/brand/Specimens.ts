import source from "../../design-system/spillway.tokens.json";
import { flatten, type FlatToken, type ShadowLayer } from "../../design-system/tokens";

export type Language = "fr" | "en";

export const tokens = flatten(source);

/** The tokens of a group, in the order of the source. */
export const group = (name: string): FlatToken[] =>
  tokens.filter(({ path }) => path.startsWith(`${name}.`));

export const nameOf = (token: FlatToken) => token.path.slice(token.path.indexOf(".") + 1);

export const purpose = (token: FlatToken, language: Language) =>
  language === "fr" ? token.extension.fr : token.description;

export type FlatShadow = FlatToken & { value: ShadowLayer | ShadowLayer[] };
