import { screen as page, within } from "@testing-library/dom";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { fakeClient } from "../src/data/client";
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
});
