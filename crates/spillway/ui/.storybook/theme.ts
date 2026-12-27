// Storybook in the colours of the design system, read from its tokens.
import { create } from "storybook/theming/create";

import tokens from "../design-system/spillway.tokens.json";
import logotype from "../src/assets/logotype-on-dark.svg";

const colour = (name: keyof Omit<typeof tokens.color, "$type">) => tokens.color[name].$value.hex;
const font = (name: "ui" | "mono") => tokens.font[name].$value.join(", ");

export const theme = create({
  base: "dark",
  brandTitle: "Spillway",
  brandImage: logotype,
  brandTarget: "_self",
  colorPrimary: colour("brand"),
  colorSecondary: colour("brand"),
  appBg: colour("bg2"),
  appContentBg: colour("bg"),
  appPreviewBg: colour("bg"),
  appBorderColor: colour("line2"),
  appBorderRadius: tokens.radius["radius-md"].$value.value,
  textColor: colour("text"),
  textMutedColor: colour("dim"),
  barBg: colour("well"),
  barTextColor: colour("dim"),
  barHoverColor: colour("accent"),
  barSelectedColor: colour("accent"),
  inputBg: colour("well"),
  inputBorder: colour("ctl"),
  inputTextColor: colour("text"),
  fontBase: font("ui"),
  fontCode: font("mono"),
});
