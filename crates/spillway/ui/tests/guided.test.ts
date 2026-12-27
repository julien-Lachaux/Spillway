import { screen as page, within } from "@testing-library/dom";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, it, vi } from "vitest";
import { createApp, defineComponent, h, reactive, type App } from "vue";

import GuidedPicture from "../src/components/GuidedPicture.vue";
import GuidedStep, { type GuidedState } from "../src/components/GuidedStep.vue";
import GuidedSteps from "../src/components/GuidedSteps.vue";
import { fakeClient } from "../src/data/client";
import { axeViolations } from "./axe";

let app: App | undefined;
afterEach(() => {
  app?.unmount();
  document.body.innerHTML = "";
});

function show(over: { state?: GuidedState; external?: boolean; status?: string; topic?: string } = {}) {
  const said = { quit: vi.fn(), act: vi.fn(), next: vi.fn(), previous: vi.fn() };
  const shown = reactive({ id: "one", state: "idle" as GuidedState, external: true, status: "", topic: undefined as string | undefined, ...over });
  const view = defineComponent(() => () =>
    h(
      GuidedSteps,
      {
        name: "Régler le dépôt",
        subject: "acme/demo",
        client: fakeClient(),
        topic: shown.topic,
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

it("opens the documentation of the step beside it, and Escape closes that first", async () => {
  document.title = "Spillway";
  const user = userEvent.setup();
  const { shown, said } = show({ topic: "guide/github#link-your-account" });
  const help = await page.findByRole("button", { name: "Aide pour cette étape" });
  expect(help.getAttribute("aria-expanded")).toBe("false");
  await user.click(help);
  await expect.poll(() => document.activeElement?.textContent).toBe("Lier votre compte");
  const panel = page.getByRole("complementary");
  expect(page.getByRole("dialog").contains(panel)).toBe(true);
  expect(help.getAttribute("aria-controls")).toBe(panel.id);
  // The section would leave the steps.
  expect(page.queryByRole("button", { name: "Ouvrir dans Documentation" })).toBeNull();
  expect(await axeViolations()).toEqual([]);
  // A link of the page stays in the panel.
  await user.click(within(panel).getAllByRole("link")[0]!);
  expect(page.getByRole("complementary")).toBe(panel);

  // The next step brings its page, and has the focus.
  Object.assign(shown, { id: "two", topic: "guide/repository#import-the-rules" });
  await within(panel).findByRole("heading", { name: "Importer les règles" });
  expect(document.activeElement).toBe(await title("Étape 3 sur 3 : Faites two"));

  await user.keyboard("{Escape}");
  await expect.poll(() => page.queryByRole("complementary")).toBeNull();
  expect(document.activeElement).toBe(help);
  expect(said.quit).not.toHaveBeenCalled();
  await user.keyboard("{Escape}");
  expect(said.quit).toHaveBeenCalledOnce();
});

it("offers no help for a step without a page", async () => {
  show();
  await title("Étape 2 sur 3 : Faites one");
  expect(page.queryByRole("button", { name: "Aide pour cette étape" })).toBeNull();
});
