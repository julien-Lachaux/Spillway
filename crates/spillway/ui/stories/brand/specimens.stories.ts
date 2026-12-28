import type { Meta, StoryObj } from "@storybook/vue3-vite";
import type { Component } from "vue";

import { fixed } from "../story";
import ColourPalette from "./ColourPalette.vue";
import Dimensions from "./Dimensions.vue";
import FontFamilies from "./FontFamilies.vue";
import Halos from "./Halos.vue";
import MainColours from "./MainColours.vue";
import Logos from "./Logos.vue";
import Pictograms from "./Pictograms.vue";
import TypeScale from "./TypeScale.vue";

// Shown by the pages of the brand guide, in both languages: not listed on their own.
const meta: Meta = { title: "Specimens", tags: ["!dev", "!autodocs"], parameters: fixed };
export default meta;

const specimen = (component: Component, args: Record<string, string>): StoryObj => ({
  render: () => ({
    components: { Specimen: component },
    setup: () => ({ args }),
    template: `<div lang="${args.language ?? "en"}"><Specimen v-bind="args" /></div>`,
  }),
});
const fr = { language: "fr" };
const en = { language: "en" };

export const LogosFr = specimen(Logos, fr);
export const LogosEn = specimen(Logos, en);
export const ColoursFr = specimen(ColourPalette, fr);
export const ColoursEn = specimen(ColourPalette, en);
export const MainColoursFr = specimen(MainColours, fr);
export const MainColoursEn = specimen(MainColours, en);
export const FontsFr = specimen(FontFamilies, fr);
export const FontsEn = specimen(FontFamilies, en);
export const TypeFr = specimen(TypeScale, fr);
export const TypeEn = specimen(TypeScale, en);
export const SpacesFr = specimen(Dimensions, { ...fr, of: "space" });
export const SpacesEn = specimen(Dimensions, { ...en, of: "space" });
export const SizesFr = specimen(Dimensions, { ...fr, of: "size" });
export const SizesEn = specimen(Dimensions, { ...en, of: "size" });
export const RadiiFr = specimen(Dimensions, { ...fr, of: "radius" });
export const RadiiEn = specimen(Dimensions, { ...en, of: "radius" });
export const HalosFr = specimen(Halos, fr);
export const HalosEn = specimen(Halos, en);
export const PictogramsAll = specimen(Pictograms, {});
