// Short messages over the screen: what an action did, or why it failed once its screen was left.
import { shallowRef } from "vue";

export interface Toast {
  id: number;
  kind: "ok" | "error";
  message: string;
}

/** How long each stays: an error is longer to read and act on. */
export const TOAST_MS: Record<Toast["kind"], number> = { ok: 4500, error: 9000 };

export function useToasts() {
  const toasts = shallowRef<Toast[]>([]);
  let last = 0;
  const show = (kind: Toast["kind"], message: string) =>
    (toasts.value = [...toasts.value, { id: ++last, kind, message }]);
  const close = (id: number) => (toasts.value = toasts.value.filter((t) => t.id !== id));
  return { toasts, show, close };
}
