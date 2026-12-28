import { within } from "@testing-library/dom";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { fakeClient } from "../src/data/client";
import { fakeWindow } from "../src/data/window";
import { CommandFailure } from "../src/failure";
import { axeViolations } from "./axe";
import { mount, unmountAll } from "./mount";

afterEach(() => {
  unmountAll();
  delete document.documentElement.dataset.window;
});

const page = within(document.body);

/** Closes the window while an agent works on `tasks`. */
async function close(tasks: string[]) {
  const user = userEvent.setup();
  const client = fakeClient();
  const quit = vi.spyOn(client, "quit");
  const shown = vi.spyOn(client, "quitShown");
  mount(client, "#/orchestrator", fakeWindow(tasks));
  await user.click(await page.findByRole("button", { name: "Fermer la fenêtre" }));
  return { user, quit, shown };
}

describe("quitting", () => {
  it("asks nothing when no agent works here", async () => {
    await close([]);
    expect(document.documentElement.dataset.window).toBe("close");
    expect(page.queryByRole("alertdialog")).toBeNull();
  });

  it("lets the agent finish: the application stays, which is what Enter and Escape do", async () => {
    for (const key of ["{Enter}", "{Escape}"]) {
      const { user, quit } = await close(["Empty cart"]);
      const question = within(await page.findByRole("alertdialog", { name: "Un agent travaille encore sur ce poste" }));
      expect(question.getByText("Empty cart")).toBeTruthy();
      expect(await axeViolations()).toEqual([]);
      expect(document.activeElement).toBe(question.getByRole("button", { name: "Laisser finir" }));
      await user.keyboard(key);
      expect(page.queryByRole("alertdialog")).toBeNull();
      expect(quit).not.toHaveBeenCalled();
      unmountAll();
    }
  });

  it("stops the agents first", async () => {
    const { user, quit, shown } = await close(["Empty cart", "Full cart"]);
    await page.findByRole("alertdialog", { name: "Des agents travaillent encore sur ce poste" });
    expect(shown).toHaveBeenCalledOnce();
    await user.click(page.getByRole("button", { name: "Arrêter et quitter" }));
    expect(quit.mock.calls).toEqual([[true]]);
  });

  it("says why an agent was not stopped, then still lets the operator quit", async () => {
    const { user, quit } = await close(["Empty cart"]);
    quit.mockRejectedValueOnce(new CommandFailure("runtime", "the session did not stop"));
    await user.click(await page.findByRole("button", { name: "Arrêter et quitter" }));
    expect(await page.findByText(/the session did not stop/)).toBeTruthy();
    expect(await axeViolations()).toEqual([]);
    await user.click(page.getByRole("button", { name: "Quitter quand même" }));
    expect(quit.mock.calls).toEqual([[true], [false]]);
  });
});
