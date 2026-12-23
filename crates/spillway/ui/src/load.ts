import { shallowRef, watchEffect } from "vue";

/**
 * A call to the client, made again when what it reads changes. `undefined`: in progress;
 * `null`: failed.
 */
export function useLoad<T>(call: () => Promise<T>) {
  const value = shallowRef<T | null | undefined>(undefined);
  watchEffect((onCleanup) => {
    let stale = false;
    onCleanup(() => (stale = true));
    value.value = undefined;
    call().then(
      (result) => stale || (value.value = result),
      () => stale || (value.value = null),
    );
  });
  return value;
}
