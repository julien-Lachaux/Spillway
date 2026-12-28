import type { InjectionKey, Ref } from "vue";

/** The footer of the dialog a form is shown in, once it is drawn. */
export const dialogFooter: InjectionKey<Ref<HTMLElement | null>> = Symbol("dialogFooter");

/** For `focusin`: the focus trap of Reka moves the focus without scrolling to it. */
export function reveal(event: FocusEvent): void {
  (event.target as HTMLElement).scrollIntoView?.({ block: "nearest" });
}
