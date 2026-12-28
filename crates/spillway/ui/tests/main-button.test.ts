import { screen as page, within } from "@testing-library/dom";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";
import { createApp, h, type App } from "vue";

import BaseButton from "../src/components/BaseButton.vue";
import DialogAction from "../src/components/DialogAction.vue";
import FormDialog from "../src/components/FormDialog.vue";
import GuidedEnd from "../src/components/GuidedEnd.vue";
import GuidedSteps from "../src/components/GuidedSteps.vue";
import { fakeClient } from "../src/data/client";
import { axeViolations } from "./axe";

let app: App | undefined;
afterEach(() => {
  app?.unmount();
  document.body.innerHTML = "";
});

function mount(view: () => ReturnType<typeof h>): void {
  document.title = "Spillway";
  app = createApp({ render: view });
  app.mount(document.body.appendChild(document.createElement("div")));
}

const actions = (sent: () => void = () => undefined) =>
  h(DialogAction, null, {
    back: () => h(BaseButton, null, () => "Retour"),
    default: () => h(BaseButton, { type: "submit", look: "primary", form: "one", onClick: sent }, () => "Créer"),
  });
const names = (selector: string) => [...document.querySelectorAll(`${selector} button`)].map((b) => b.textContent!.trim());

describe("the main button", () => {
  it("is the last one of the footer of a dialog, and what goes back the first", async () => {
    mount(() => h(FormDialog, { title: "Créer" }, () => h("form", { id: "one" }, [h("input", { "aria-label": "Nom" }), actions()])));
    await page.findByRole("button", { name: "Créer" });
    expect(names(".dialog-actions")).toEqual(["Retour", "Annuler", "Créer"]);
    expect(names("form")).toEqual([]);
    expect(await axeViolations()).toEqual([]);
  });

  it("still sends its form from the footer", async () => {
    const user = userEvent.setup();
    let sent = 0;
    mount(() =>
      h(FormDialog, { title: "Créer" }, () =>
        h("form", { id: "one", onSubmit: (event: Event) => (event.preventDefault(), sent++) }, [actions()]),
      ),
    );
    await user.click(await page.findByRole("button", { name: "Créer" }));
    expect(sent).toBe(1);
  });

  it("is in the bar of the guided steps, after the step", async () => {
    mount(() =>
      h(
        GuidedSteps,
        { name: "Régler", client: fakeClient(), steps: [{ id: "a", label: "A", state: "current" }] },
        () => h("div", [h("h1", "Une étape"), h("form", { id: "one" }), actions()]),
      ),
    );
    await page.findByRole("button", { name: "Créer" });
    expect(names(".step-bar")).toEqual(["Retour", "Créer"]);
    expect(within(document.querySelector<HTMLElement>(".guided-scroll")!).queryByRole("button", { name: "Créer" })).toBeNull();
    expect(await axeViolations()).toEqual([]);
  });

  it("keeps that place on the last page", async () => {
    mount(() =>
      h(GuidedSteps, { name: "Régler", client: fakeClient(), steps: [{ id: "a", label: "A", state: "checked" }] }, () =>
        h(GuidedEnd, { title: "Fini", checked: [{ label: "A", text: "Vérifiée" }] }),
      ),
    );
    await expect.poll(() => names(".step-bar")).toHaveLength(1);
  });

  it("stays in the flow without a frame", () => {
    mount(actions);
    expect(names("p.actions")).toEqual(["Retour", "Créer"]);
  });
});
