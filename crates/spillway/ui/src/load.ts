import { nextTick, shallowRef, watchEffect } from "vue";

/** Counts the readings of the app: what is shown is read again with each. */
const readings = shallowRef(0);
/** Those of them that the operator asked for. */
const asked = shallowRef(0);
/** Set while the app puts newer data in place of the same: what is shown stays until then. */
let keeping = false;

/** Put newer data in place, without a "loading" in the meantime. */
export async function keep(put: () => void): Promise<void> {
  keeping = true;
  try {
    put();
    await nextTick();
  } finally {
    keeping = false;
  }
}

/** Same, and what the screens read for themselves is read again. `byOperator`: they asked for it. */
export function reread(put: () => void, byOperator = false): Promise<void> {
  return keep(() => {
    put();
    readings.value++;
    if (byOperator) asked.value++;
  });
}

/**
 * A call to the client, made again when what it reads changes or the app reads again.
 * `undefined`: in progress; `null`: failed. `onlyWhenAsked`: what is shown is being decided on,
 * and only a reading that the operator asks for replaces it.
 */
export function useLoad<T>(call: () => Promise<T>, options: { onlyWhenAsked?: boolean } = {}) {
  const value = shallowRef<T | null | undefined>(undefined);
  watchEffect((onCleanup) => {
    let stale = false;
    onCleanup(() => (stale = true));
    void (options.onlyWhenAsked ? asked : readings).value;
    if (!keeping) value.value = undefined;
    call().then(
      (result) => stale || (value.value = result),
      () => stale || (value.value = null),
    );
  });
  return value;
}
