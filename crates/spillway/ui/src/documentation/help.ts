// Opening the help panel from anywhere: a screen, or an error it shows.
import { inject, type InjectionKey } from "vue";

import type { Place } from "./pages";

/** `null` where the panel cannot be reached: a dialog holds the focus and the pointer. */
export type OpenHelp = ((to: Place) => void) | null;
export const helpKey: InjectionKey<OpenHelp> = Symbol("help");
export const useHelp = (): OpenHelp => inject(helpKey, null);
