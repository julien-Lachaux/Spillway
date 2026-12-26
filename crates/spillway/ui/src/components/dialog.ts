import type { InjectionKey, Ref } from "vue";

/** The footer of the dialog a form is shown in, once it is drawn. */
export const dialogFooter: InjectionKey<Ref<HTMLElement | null>> = Symbol("dialogFooter");
