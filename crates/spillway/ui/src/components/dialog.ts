import { onMounted, onUnmounted, type InjectionKey, type Ref } from "vue";

/** The footer of the dialog a form is shown in, once it is drawn. */
export const dialogFooter: InjectionKey<Ref<HTMLElement | null>> = Symbol("dialogFooter");

/**
 * For `focusin`: the focus trap of Reka moves the focus without scrolling to it. Not while a pointer
 * is pressed: what is under it would leave before the release, and the click would be lost.
 */
export function useReveal(): (event: FocusEvent) => void {
  let pressed = false;
  const press = (): void => void (pressed = true);
  const release = (): void => void (pressed = false);
  onMounted(() => {
    window.addEventListener("pointerdown", press, true);
    window.addEventListener("pointerup", release, true);
    window.addEventListener("pointercancel", release, true);
  });
  onUnmounted(() => {
    window.removeEventListener("pointerdown", press, true);
    window.removeEventListener("pointerup", release, true);
    window.removeEventListener("pointercancel", release, true);
  });
  return (event) => {
    if (!pressed) (event.target as HTMLElement).scrollIntoView?.({ block: "nearest" });
  };
}
