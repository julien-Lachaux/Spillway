import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";

import { fakeClient } from "../src/data/client";
import { axeViolations } from "./axe";
import { mount, unmountAll } from "./mount";

afterEach(unmountAll);

const hash = "#/workspaces/local%2Fdemo-site-fix-login";

describe("the workspace screen", () => {
  it("opens from its project with the keyboard", async () => {
    const user = userEvent.setup();
    const screen = mount(fakeClient(), "#/projects/demo-site");
    (await screen.findByRole("link", { name: "fix/login" })).focus();
    await user.keyboard("{Enter}");
    expect(await screen.findByRole("heading", { level: 1, name: "fix/login" })).toBeTruthy();
  });

  it("shows the containers and the logs, the logs as text only", async () => {
    const user = userEvent.setup();
    const screen = mount(fakeClient(), hash);
    const web = (await screen.findByRole("rowheader", { name: "ws-demo-site-fix-login-web" })).closest("tr")!;
    expect(web.textContent).toContain("50 Mo");
    expect(web.textContent).toContain("En marche");
    const db = screen.getByRole("rowheader", { name: "ws-demo-site-fix-login-db" }).closest("tr")!;
    expect(db.textContent).toContain("Arrêté");
    expect(web.textContent).toContain("1 CPU, 512m, 256 processus (environnement)");
    await user.click(screen.getByRole("tab", { name: "Journaux" }));
    const log = await screen.findByRole("log", { name: "Journaux de l'atelier" });
    expect(log.textContent).toContain("listening on :80");
    expect(log.textContent).toContain("<img src=x onerror=alert(1)>");
    expect(log.querySelector("img")).toBeNull();
  });

  it("says that an unreachable environment gives neither", async () => {
    const user = userEvent.setup();
    const screen = mount(fakeClient(), "#/workspaces/dev-server-2%2Fdemo-api-feat-tokens");
    expect(await screen.findByText(/Conteneurs inconnus/)).toBeTruthy();
    await user.click(screen.getByRole("tab", { name: "Journaux" }));
    expect(await screen.findByText(/Journaux inconnus/)).toBeTruthy();
  });

  it("says when the workspace is not known", async () => {
    const screen = mount(fakeClient(), "#/workspaces/local%2Fnowhere");
    expect(await screen.findByText("Cet atelier n'est pas connu.")).toBeTruthy();
  });

  it("has no violation that axe can see without a browser", async () => {
    const user = userEvent.setup();
    const screen = mount(fakeClient(), hash);
    await screen.findByRole("rowheader", { name: "ws-demo-site-fix-login-web" });
    expect(await axeViolations()).toEqual([]);
    await user.click(screen.getByRole("tab", { name: "Journaux" }));
    await screen.findByRole("log");
    expect(await axeViolations()).toEqual([]);
  });
});

it("shows the state of the worktree and who created the workspace", async () => {
  const screen = mount(fakeClient(), hash);
  await screen.findByRole("heading", { level: 1, name: "fix/login" });
  expect(await screen.findByText("2 fichiers non commités")).toBeTruthy();
  expect(screen.getByRole("button", { name: "Ouvrir l'atelier demo-site-fix-login dans le navigateur" }).textContent).toBe("Ouvrir l'atelier ↗");
});
