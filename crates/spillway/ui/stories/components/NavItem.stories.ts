import type { Meta, StoryObj } from "@storybook/vue3-vite";

import SectionIcon from "../../src/components/SectionIcon.vue";
import { fixed, states } from "../story";

const meta: Meta = {
  title: "Composants basiques/NavItem",
  tags: ["stable", "v1.2.0"],
  parameters: { ...fixed, ...states },
};
export default meta;

const menu = (folded: boolean) => () => ({
  components: { SectionIcon },
  setup: () => ({
    entries: [
      { screen: "overview", label: "Vue d’ensemble", keys: "g v" },
      { screen: "environments", label: "Environnements", keys: "g e", current: true },
      { screen: "projects", label: "Projets", keys: "g p", state: "is-hovered" },
      { screen: "workspaces", label: "Ateliers", keys: "g a", state: "is-focused" },
    ],
  }),
  template: `<nav class="sidebar ${folded ? "folded" : ""}" ${folded ? 'style="--sidebar-now: 60px"' : ""} aria-label="Sections"><ul>
    <li v-for="entry in entries" :key="entry.screen">
      <a href="#" :title="entry.label" :class="entry.state" :aria-current="entry.current ? 'page' : undefined" @click.prevent>
        <span class="nav-icon"><SectionIcon :screen="entry.screen" /></span><span class="label">{{ entry.label }}</span>
        <kbd aria-hidden="true">{{ entry.keys }}</kbd>
      </a>
    </li></ul></nav>`,
});

/** At rest, current, hovered and focused. */
export const Open: StoryObj = { render: menu(false) };

/** Folded to its pictures: the words are still read. */
export const Folded: StoryObj = { render: menu(true) };
