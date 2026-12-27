import { screen as page, within } from "@testing-library/dom";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { fakeClient } from "../src/data/client";
import { CommandFailure } from "../src/failure";
import { axeViolations } from "./axe";
import { mount, unmountAll } from "./mount";

afterEach(unmountAll);

const main = () => within(document.querySelector("main")!);
const button = (name: string | RegExp) => page.getByRole("button", { name });
const linked = () => fakeClient({ github: "octo-example" });
describe("the GitHub section of the configuration", () => {
  it("unlinks only once confirmed, and says how to revoke", async () => {
    const user = userEvent.setup();
    const client = linked();
    const unlink = vi.spyOn(client, "unlinkGithub");
    mount(client, "#/configuration");
    expect(await page.findByText("octo-example")).toBeTruthy();
    await user.click(button("Délier le compte GitHub"));
    const question = await page.findByRole("alertdialog");
    await user.click(within(question).getByRole("button", { name: "Annuler" }));
    expect(unlink).not.toHaveBeenCalled();

    await user.click(button("Délier le compte GitHub"));
    await user.click(within(await page.findByRole("alertdialog")).getByRole("button", { name: "Délier le compte GitHub" }));
    expect(await page.findByText("Aucun compte GitHub n'est lié.")).toBeTruthy();
    expect(main().getByText(/Authorized GitHub Apps/)).toBeTruthy();
    expect(page.queryByRole("button", { name: "Délier le compte GitHub" })).toBeNull();
    expect(unlink).toHaveBeenCalledTimes(1);
    expect(await axeViolations()).toEqual([]);
  });

  it("offers to erase a link that no longer works", async () => {
    const client = linked();
    client.githubStatus = () => Promise.reject(new Error("link again (failed)"));
    mount(client, "#/configuration");
    expect((await page.findByRole("alert")).textContent).toContain("link again");
    expect(button("Délier le compte GitHub")).toBeTruthy();
  });

  it("checks the link when asked, and says when it was", async () => {
    const user = userEvent.setup();
    const client = linked();
    const status = vi.spyOn(client, "githubStatus");
    mount(client, "#/configuration");
    expect(await page.findByText("Valide")).toBeTruthy();
    expect(main().getByText(/^vérifié à \d\d:\d\d$/)).toBeTruthy();
    expect(main().getByText(/^Lecture des dépôts choisis/)).toBeTruthy();
    const before = status.mock.calls.length;
    await user.click(button("Vérifier le lien"));
    expect(await page.findByText("Le lien avec GitHub est valide.")).toBeTruthy();
    expect(status.mock.calls.length).toBeGreaterThan(before);
    expect(await axeViolations()).toEqual([]);
  });

  it.each([
    ["github_unreachable", "Non vérifié", "warning", "GitHub est injoignable."],
    ["github_link_lost", "Refusé par GitHub", "danger", "Déliez le compte, puis liez-le"],
  ])("keeps the account when a check fails with %s", async (code, state, severity, words) => {
    const user = userEvent.setup();
    const client = linked();
    mount(client, "#/configuration");
    await page.findByText("Valide");
    client.githubStatus = () => Promise.reject(new CommandFailure(code));
    await user.click(button("Vérifier le lien"));
    expect((await page.findByText(state)).getAttribute("data-severity")).toBe(severity);
    expect(main().getByText("octo-example")).toBeTruthy();
    expect(page.queryByText("Le lien avec GitHub est valide.")).toBeNull();
    expect(page.queryByText(/^vérifié à/)).toBeNull();
    // Said once.
    const alerts = page.getAllByRole("alert");
    expect(alerts).toHaveLength(1);
    expect(alerts[0]!.textContent).toContain(words);
    expect(button("Délier le compte GitHub")).toBeTruthy();
    expect(await axeViolations()).toEqual([]);
  });

  it("says what the app lacks instead of its permissions", async () => {
    const client = linked();
    client.githubAccess = () => Promise.resolve([]);
    mount(client, "#/configuration");
    expect(await page.findByText("L'app n'est plus installée.")).toBeTruthy();
    expect(page.queryByText(/^Lecture des dépôts choisis/)).toBeNull();
  });
});
