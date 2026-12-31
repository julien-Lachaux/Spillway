import { screen as page, waitFor, within } from "@testing-library/dom";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { fakeClient, type FakeData } from "../src/data/client";
import { CommandFailure } from "../src/failure";
import { axeViolations } from "./axe";
import { mount, unmountAll } from "./mount";

afterEach(unmountAll);

const IMAGE = `registry.example.com/agent:1@sha256:${"cd".repeat(32)}`;
const linked = (data: Partial<FakeData> = {}) => fakeClient({ github: "octo-example", ...data });
const change = () => page.findByRole("button", { name: "Changer le mode des agents" });
const described = (element: Element) => document.getElementById(element.getAttribute("aria-describedby") ?? "")?.textContent?.trim();

/** The dialog, once GitHub is read. */
async function openDialog(user: ReturnType<typeof userEvent.setup>) {
  const button = await change();
  await waitFor(() => expect(button.getAttribute("aria-disabled")).toBe("false"));
  await user.click(button);
  const dialog = await page.findByRole("dialog", { name: "Mode des agents de demo-site" });
  return { button, dialog, submit: within(dialog).getByRole("button", { name: "Ouvrir la pull request" }) };
}

describe("the mode of the agents on the page of a project", () => {
  it("offers the delivered modes, the current one checked, and says why nothing is sent yet", async () => {
    const user = userEvent.setup();
    mount(linked(), "#/projects/demo-site");
    const { button, dialog, submit } = await openDialog(user);
    const radios = within(dialog).getAllByRole<HTMLInputElement>("radio");
    expect(radios.map((r) => r.value)).toEqual(["standard", "sandbox", "container"]);
    const current = radios.find((r) => r.checked)!;
    expect(submit.getAttribute("aria-disabled")).toBe("true");
    expect(described(submit)).toBe("C'est le mode actuel : choisissez-en un autre.");
    expect(current.closest("label")!.textContent).toContain("(actuel)");
    expect(await axeViolations()).toEqual([]);
    await user.keyboard("{Escape}");
    await waitFor(() => expect(page.queryByRole("dialog")).toBeNull());
    expect(document.activeElement).toBe(button);
  });

  it("offers only the modes that are delivered", async () => {
    const user = userEvent.setup();
    mount(linked({ modes: { "acme/demo-site": { modes: ["standard", "container"] } } }), "#/projects/demo-site");
    const { dialog } = await openDialog(user);
    expect(within(dialog).getAllByRole<HTMLInputElement>("radio").map((r) => r.value)).toEqual(["standard", "container"]);
  });

  it("asks for a pinned image and warns of the commands before it opens a pull request", async () => {
    const user = userEvent.setup();
    const client = linked({
      modes: { "acme/demo-site": { isolation: "standard", image: null, needs_image: true, has_up_command: true } },
    });
    const send = vi.spyOn(client, "changeAgentMode");
    const open = vi.spyOn(client, "openRepositoryPage");
    mount(client, "#/projects/demo-site");
    const { button, dialog, submit } = await openDialog(user);
    expect(dialog.textContent).not.toContain("workspace.up");

    await user.click(within(dialog).getByRole("radio", { name: /Conteneur/ }));
    expect(dialog.textContent).toContain("workspace.up");
    expect(described(submit)).toBe("Indiquez l'image des agents pour le mode conteneur.");
    const image = within(dialog).getByRole("textbox", { name: "Image des agents" });
    await user.type(image, "registry.example.com/agent:1");
    expect(image.getAttribute("aria-invalid")).toBe("true");
    expect(described(submit)).toBe("Cette image n'est pas épinglée par empreinte.");
    await user.click(submit);
    expect(send).not.toHaveBeenCalled();
    expect(await axeViolations()).toEqual([]);

    await user.clear(image);
    await user.type(image, IMAGE);
    await user.click(submit);
    await waitFor(() => expect(page.queryByRole("dialog")).toBeNull());
    expect(send).toHaveBeenCalledWith("acme/demo-site", "container", IMAGE);
    // The change waits: it is shown, and no other can be chosen.
    await page.findByText("Pull request n° 40 en attente de revue");
    expect(page.getByText("https://github.com/acme/demo-site/pull/40")).toBeTruthy();
    expect(button.getAttribute("aria-disabled")).toBe("true");
    expect(described(button)).toContain("Un changement attend sa revue");
    await waitFor(() => expect(document.activeElement).toBe(button));
    await user.click(button);
    expect(page.queryByRole("dialog")).toBeNull();
    await user.click(page.getByRole("button", { name: "Ouvrir la pull request sur GitHub, n° 40" }));
    expect(open).toHaveBeenCalledWith("acme/demo-site", { pull: 40 });
    expect(await axeViolations()).toEqual([]);
  });

  it("shows a change that already waits, its title as plain text", async () => {
    const pending = { number: 7, title: "<img src=x onerror=alert(1)>", url: "https://github.com/acme/demo-site/pull/7" };
    mount(linked({ modes: { "acme/demo-site": { pending } } }), "#/projects/demo-site");
    await page.findByText("Pull request n° 7 en attente de revue");
    expect(document.querySelector("main")!.textContent).toContain(pending.title);
    expect(document.querySelector("main img[src=x]")).toBeNull();
    expect((await change()).getAttribute("aria-disabled")).toBe("true");
  });

  it("does not ask for an image the project already has", async () => {
    const user = userEvent.setup();
    const client = linked({ modes: { "acme/demo-site": { isolation: "standard", image: IMAGE, needs_image: false } } });
    const send = vi.spyOn(client, "changeAgentMode");
    mount(client, "#/projects/demo-site");
    const { dialog, submit } = await openDialog(user);
    await user.click(within(dialog).getByRole("radio", { name: /Conteneur/ }));
    expect(within(dialog).queryByRole("textbox")).toBeNull();
    expect(dialog.textContent).toContain(IMAGE);
    await user.click(submit);
    await waitFor(() => expect(send).toHaveBeenCalledWith("acme/demo-site", "container", null));
  });

  it("offers no help on a refusal, which would open under the dialog", async () => {
    const user = userEvent.setup();
    const client = linked();
    client.changeAgentMode = () => Promise.reject(new CommandFailure("busy", "another call runs"));
    mount(client, "#/projects/demo-site");
    const { dialog, submit } = await openDialog(user);
    await user.click(within(dialog).getAllByRole<HTMLInputElement>("radio").find((r) => r.value === "sandbox")!);
    await user.click(submit);
    await within(dialog).findByRole("alert");
    expect(within(dialog).queryByRole("button", { name: "Que faire ?" })).toBeNull();
  });

  it("stays open on a refusal, and says why", async () => {
    const user = userEvent.setup();
    const client = linked();
    client.changeAgentMode = () => Promise.reject(new CommandFailure("git_failed", "cannot push: denied"));
    mount(client, "#/projects/demo-site");
    const { dialog, submit } = await openDialog(user);
    const other = within(dialog)
      .getAllByRole<HTMLInputElement>("radio")
      .find((r) => !r.checked && r.value !== "container")!;
    await user.click(other);
    await user.click(submit);
    const alert = await within(dialog).findByRole("alert");
    expect(alert.textContent).toContain("Git ne joint pas GitHub");
    expect(within(dialog).getByText("cannot push: denied")).toBeTruthy();
    expect(await axeViolations()).toEqual([]);
  });

  it("shows the mode of GitHub over what a clone says", async () => {
    mount(linked({ modes: { "acme/demo-site": { isolation: "sandbox" } } }), "#/projects/demo-site");
    await page.findByText("Sandbox");
    expect(page.queryByText("Conteneur")).toBeNull();
  });

  it("does not blame GitHub for a commit that fails on this workstation", async () => {
    const user = userEvent.setup();
    const client = linked();
    client.changeAgentMode = () => Promise.reject(new CommandFailure("git_commit_failed", "cannot commit: no identity"));
    mount(client, "#/projects/demo-site");
    const { dialog, submit } = await openDialog(user);
    expect(dialog.textContent).toContain("Sandbox ou conteneur est exigé pour un dépôt pas encore déclaré fiable");
    await user.click(within(dialog).getByRole("radio", { name: /Standard/ }));
    await user.click(submit);
    const alert = await within(dialog).findByRole("alert");
    expect(alert.textContent).toContain("Git n'a pas pu enregistrer le changement sur ce poste");
    expect(alert.textContent).not.toContain("joint pas GitHub");
  });

  it("blocks the button and says why when GitHub cannot be read", async () => {
    mount(fakeClient(), "#/projects/demo-site");
    const button = await change();
    await waitFor(() => expect(described(button)).toBe("Le mode ne peut pas être changé tant que GitHub n'est pas lu."));
    expect(button.getAttribute("aria-disabled")).toBe("true");
    const mode = within(document.querySelector<HTMLElement>(".summary")!);
    expect(mode.getByRole("link", { name: "Lier un compte GitHub" })).toBeTruthy();
    expect(page.getByRole("button", { name: "Vérifier à nouveau le mode des agents" })).toBeTruthy();
    expect(await axeViolations()).toEqual([]);
  });
});
