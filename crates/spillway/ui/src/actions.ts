// How a screen runs an action: the app reads the data again and announces what was done.
import { inject, type InjectionKey } from "vue";

export type Perform = (action: () => Promise<void>, done: string | (() => string)) => Promise<void>;

export const performKey: InjectionKey<Perform> = Symbol("perform");

export function usePerform(): Perform {
  return inject(performKey)!;
}

/** Runs an action that starts a workspace: the environments are read again while it lasts. */
export type Watch = <T>(action: () => Promise<T>) => Promise<T>;

export const watchKey: InjectionKey<Watch> = Symbol("watch");

export function useWatch(): Watch {
  return inject(watchKey)!;
}

/** Between two readings of the environments while a start is in progress. */
export const WATCH_MS = 2000;
