import { screen as page, within } from "@testing-library/dom";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, it, vi } from "vitest";
import { createApp, defineComponent, h, reactive, type App } from "vue";

import GuidedPicture from "../src/components/GuidedPicture.vue";
import GuidedStep, { type GuidedState } from "../src/components/GuidedStep.vue";
import GuidedSteps from "../src/components/GuidedSteps.vue";
import { axeViolations } from "./axe";

let app: App | undefined;
afterEach(() => {
  app?.unmount();
  document.body.innerHTML = "";
});

function show(over: { state?: GuidedState; external?: boolean; status?: string } = {}) {
  const said = { quit: vi.fn(), act: vi.fn(), next: vi.fn(), previous: vi.fn() };
  const shown = reactive({ id: "one", state: "idle" as GuidedState, external: true, status: "", ...over });
  const view = defineComponent(() => () =>
    h(
      GuidedSteps,
      {
        name: "Régler le dépôt",
        subject: "acme/demo",
        steps: ["zero", "one", "two"].map((id) => ({
          id,
          label: id,
          state: id === shown.id ? ("current" as const) : id === "zero" ? ("checked" as const) : ("todo" as const),
        })),
        onQuit: said.quit,
      },
      {
        default: ({ position }: { position: string }) =>
          h(
            GuidedStep,
            {
              key: shown.id,
              title: `Faites ${shown.id}`,
              position,
              say: "Pourquoi.",
              copies: [{ label: "Titre", value: "spillway box" }],
              todo: ["Cochez **Allow write access**, puis <b>rien</b>."],
              action: "Ouvrir GitHub",
              external: shown.external,
              manual: "C'est fait",
              state: shown.state,
              status: shown.status,
              previous: true,
              onAct: said.act,
              onNext: said.next,
              onPrevious: said.previous,
            },
            { picture: () => h(GuidedPicture, { address: "github.com/x", caption: "Là." }, () => h("div", "Add key")) },
          ),
      },
    ),
  );
  app = createApp(view);
  app.mount(document.body.appendChild(document.createElement("div")));
  return { shown, said };
}

const title = (name: string) => page.findByRole("heading", { level: 1, name });

it("gives the focus to the title of each step, and says where it stands", async () => {
  const { shown } = show();
  const first = await title("Étape 2 sur 3 : Faites one");
  await expect.poll(() => document.activeElement).toBe(first);
  const steps = within(page.getByRole("list", { name: "Étapes" })).getAllByRole("listitem");
  expect(steps.map((s) => s.textContent?.replace(/\s+/g, " ").trim())).toEqual([
    "zero ✓ Vérifiée",
    "one En cours",
    "two À faire",
  ]);
  expect(steps[1]!.getAttribute("aria-current")).toBe("step");
  shown.id = "two";
  const second = await title("Étape 3 sur 3 : Faites two");
  await expect.poll(() => document.activeElement).toBe(second);
});

it("has no violation that axe can see, and reads its instructions as text", async () => {
  document.title = "Spillway";
  show();
  await title("Étape 2 sur 3 : Faites one");
  expect(await axeViolations()).toEqual([]);
  expect(page.getByText("Allow write access").tagName).toBe("STRONG");
  expect(page.getByText(/<b>rien<\/b>/)).toBeTruthy();
  expect(page.queryByRole("figure")).toBeNull();
  expect(page.getByRole("button", { name: "Copier : Titre" })).toBeTruthy();
});

it.each([
  ["idle", true, "Ouvrir GitHub", "act"],
  ["opened", true, "C'est fait", "next"],
  ["waiting", true, "Rouvrir la page", "act"],
  ["failed", true, "Ouvrir GitHub", "act"],
  ["failed", false, "Réessayer", "act"],
  ["checked", true, "Continuer", "next"],
] as const)("offers one main button when %s (external: %s)", async (state, external, name, event) => {
  const { said } = show({ state, external, status: "Voilà." });
  await userEvent.click(await page.findByRole("button", { name: new RegExp(`^${name}`) }));
  expect(said[event]).toHaveBeenCalledOnce();
  expect(page.getAllByRole("status").some((s) => s.textContent?.includes("Voilà."))).toBe(true);
});

it("does not check twice at once, and keeps the focus on the button through the states", async () => {
  const { shown, said } = show({ external: false });
  const button = await page.findByRole("button", { name: "Ouvrir GitHub" });
  await userEvent.click(button);
  shown.state = "waiting";
  await expect.poll(() => button.getAttribute("aria-disabled")).toBe("true");
  await userEvent.click(button);
  expect(said.act).toHaveBeenCalledOnce();
  shown.state = "checked";
  await page.findByRole("button", { name: "Continuer" });
  expect(document.activeElement).toBe(button);
});

it("is left with its button or with Escape", async () => {
  const { said } = show();
  await userEvent.click(await page.findByRole("button", { name: "Quitter et reprendre plus tard" }));
  await userEvent.keyboard("{Escape}");
  expect(said.quit).toHaveBeenCalledTimes(2);
  await userEvent.click(page.getByRole("button", { name: "← Étape précédente" }));
  expect(said.previous).toHaveBeenCalledOnce();
});
