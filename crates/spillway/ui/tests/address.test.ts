import { screen as page } from "@testing-library/dom";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { createApp, h, type App, type VNode } from "vue";

import AddressLink from "../src/components/AddressLink.vue";
import ReadyAddress from "../src/components/ReadyAddress.vue";
import { axeViolations } from "./axe";

const URL = "https://demo.dev.example.com/";
let app: App | undefined;
beforeEach(() => {
  document.title = "Spillway";
});
afterEach(() => {
  app?.unmount();
  document.body.innerHTML = "";
});

function mount(view: () => VNode): void {
  app = createApp({ render: () => h("main", [h("h1", "Ateliers"), view()]) });
  app.mount(document.body.appendChild(document.createElement("div")));
}

describe("an address", () => {
  it("opens in the browser, says so, and is copied second", async () => {
    const user = userEvent.setup();
    mount(() => h(AddressLink, { url: URL }));
    const link = page.getByRole("link", { name: `${URL} (s'ouvre dans le navigateur)` });
    expect([link.getAttribute("href"), link.getAttribute("target"), link.getAttribute("rel")]).toEqual([URL, "_blank", "noreferrer"]);
    await user.click(page.getByRole("button", { name: `Copier ${URL}` }));
    expect(await navigator.clipboard.readText()).toBe(URL);
    expect(await axeViolations()).toEqual([]);
  });

  it("is shortened in a table, whole in its tooltip", () => {
    mount(() => h(AddressLink, { url: URL, short: true, noCopy: true }));
    const link = page.getByRole("link", { name: /^demo\.dev\.example\.com / });
    expect(link.title).toBe(URL);
    expect(page.queryByRole("button")).toBeNull();
  });

  it.each(["javascript:alert(1)", "file:///etc/passwd", "data:text/html,x", " https://demo.example.com"])(
    "does not open %s",
    (url) => {
      mount(() => h("div", [h(AddressLink, { url }), h(ReadyAddress, { title: "Fini.", url })]));
      expect(page.queryByRole("link")).toBeNull();
      expect(document.body.textContent).toContain(url);
    },
  );

  it("is large once ready, with the button that opens it first", async () => {
    mount(() => h(ReadyAddress, { title: "Déploiement terminé.", url: URL }, { more: () => h("a", { href: "#/projects" }, "Voir les projets") }));
    expect(page.getByText(URL).className).toContain("where");
    const names = [...document.querySelectorAll(".actions :is(a, button)")].map((one) => one.textContent);
    expect(names).toEqual(["Ouvrir l'atelier ↗ (s'ouvre dans le navigateur)", "Copier l'adresse", "Voir les projets"]);
    expect(await axeViolations()).toEqual([]);
  });
});
