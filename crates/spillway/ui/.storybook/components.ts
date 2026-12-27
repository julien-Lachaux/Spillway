import registry from "../design-system/components.json";
import type { ComponentEntry } from "../design-system/components";

const entries = registry as Record<string, ComponentEntry>;

/** The entry of a component of the design system, by its name. */
export const componentOf = (name: string): ComponentEntry | undefined => entries[name];

/** The complex components that a basic one is part of. */
export const usersOf = (name: string): string[] =>
  Object.keys(entries).filter((other) => entries[other]!.parts.includes(name));
