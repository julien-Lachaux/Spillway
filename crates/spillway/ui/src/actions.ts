// How a screen runs an action: the app reads the data again and announces what was done.
import { inject, type InjectionKey } from "vue";

export type Perform = (action: () => Promise<void>, done: string | (() => string)) => Promise<void>;

export const performKey: InjectionKey<Perform> = Symbol("perform");

export function usePerform(): Perform {
  return inject(performKey)!;
}
