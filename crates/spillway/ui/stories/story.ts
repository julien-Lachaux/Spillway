import type { ArgTypes } from "@storybook/vue3-vite";

/**
 * The states that only a pointer or a keyboard gives, shown at rest: an element of one of these
 * classes is drawn as if it were hovered or focused.
 */
export const states = {
  pseudo: { hover: [".is-hovered"], focusVisible: [".is-focused"], focus: [".is-focused"] },
};

/** What covers the window is shown in a frame of its own on the page of a component. */
export const framed = (height: number) => ({
  docs: { story: { inline: false, height: `${height}px` } },
});

/** For a story that has nothing to set. */
export const fixed: { controls: { disable: true }; argTypes?: ArgTypes } = {
  controls: { disable: true },
};
