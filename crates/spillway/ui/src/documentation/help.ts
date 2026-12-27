// Opening the help panel from anywhere: a screen, or an error it shows.
import { inject, type InjectionKey } from "vue";

import type { Place } from "./pages";

/** `null` out of the application, as in the test of a component. */
export type OpenHelp = ((to: Place) => void) | null;
export const helpKey: InjectionKey<OpenHelp> = Symbol("help");
export const useHelp = (): OpenHelp => inject(helpKey, null);
