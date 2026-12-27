import { createElement } from "react";
import { addons } from "storybook/manager-api";

import { componentOf } from "./components";
import { theme } from "./theme";

addons.setConfig({
  theme,
  sidebar: {
    // The version and the status of a component, beside its name.
    renderLabel: (item) => {
      const component = item.type === "component" ? componentOf(item.name) : undefined;
      if (!component) return item.name;
      const { version, status } = component;
      const detail = status === "stable" ? version : `${version} · ${status}`;
      return createElement(
        "span",
        null,
        `${item.name} `,
        createElement("small", { style: { opacity: 0.8 } }, detail),
      );
    },
  },
});
