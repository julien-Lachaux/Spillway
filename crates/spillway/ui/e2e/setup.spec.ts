import { axeViolations, expect, linkGithub, open, test, title } from "./fixtures";

test("an environment is added with the keyboard, after the fingerprint is confirmed", async ({ page }) => {
  await open(page, "#/add-environment");
  await page.getByLabel(/^Nom/).fill("dev-9");
  await page.getByLabel(/^Adresse/).fill("dev-9");
  await page.getByLabel(/^Adresse/).press("Enter");
  await expect(page.getByText("SHA256:made-up-fingerprint-of-dev-9")).toBeVisible();
  await expect(page.getByText("agent@dev-9.example.com, port 22")).toBeVisible();
  const add = page.getByRole("button", { name: "Ajouter", exact: true });
  await expect(add).toHaveAttribute("aria-disabled", "true");
  expect(await axeViolations(page)).toEqual([]);
  await page.getByRole("checkbox", { name: /Cette empreinte/ }).press("Space");
  await add.press("Enter");
  await expect(title(page)).toHaveText("dev-9");
});

for (const [address, why, tied] of [
  ["agent@refused", /refuse la clé SSH/, true],
  ["unknown", /Aucune machine ne porte ce nom/, true],
  ["agent@unreachable", /ne répond pas/, false],
  ["agent@empty", /n'y est pas installé/, false],
  ["agent@legacy", /ancien outil/, false],
  ["-oProxyCommand=id", /sans tiret au début/, true],
] as const) {
  test(`an environment at ${address} is refused with its own message`, async ({ page }) => {
    await open(page, "#/add-environment");
    await page.getByLabel(/^Nom/).fill("dev-9");
    const field = page.getByLabel(/^Adresse/);
    await field.fill(address);
    await page.getByRole("button", { name: "Tester la connexion" }).press("Enter");
    await expect(page.getByRole("alert")).toHaveText(why);
    if (tied) {
      await expect(field).toHaveAttribute("aria-invalid", "true");
      await expect(field).toBeFocused();
    } else await expect(field).not.toHaveAttribute("aria-invalid", "true");
    expect(await axeViolations(page)).toEqual([]);
  });
}

for (const [width, height] of [
  [1280, 800],
  [800, 600],
  [640, 400],
] as const) {
  for (const [address, focused] of [
    ["agent@unreachable", "Tester la connexion"],
    ["unknown", "Adresse"],
  ] as const) {
    test(`the refusal of ${address} is in sight in a window of ${width}×${height}`, async ({ page }) => {
      await page.setViewportSize({ width, height });
      await open(page, "#/add-environment");
      await page.getByLabel(/^Nom/).fill("dev-9");
      await page.getByLabel(/^Adresse/).fill(address);
      await page.getByRole("button", { name: "Tester la connexion" }).press("Enter");
      await expect(page.getByRole("alert")).toBeInViewport({ ratio: 0.98 });
      await expect(page.getByText("Détail technique")).toBeInViewport({ ratio: 0.98 });
      const focus = focused === "Adresse" ? page.getByLabel(/^Adresse/) : page.getByRole("button", { name: focused });
      await expect(focus).toBeFocused();
      await expect(focus).toBeInViewport({ ratio: 0.98 });
    });
  }
}

test("GitHub is set up with the keyboard, from the configuration", async ({ page }) => {
  await open(page, "#/configuration");
  await page.getByRole("button", { name: "Reprendre la configuration" }).press("Enter");
  const step = (name: string) => page.getByRole("heading", { level: 1, name });
  await expect(step("Étape 3 sur 4 : Liez votre compte")).toBeFocused();
  await expect(page.locator("code", { hasText: "ABCD-1234" })).toBeVisible();
  expect(await axeViolations(page)).toEqual([]);
  // Left, then taken up again at the same step, with the focus back where it came from.
  await page.getByRole("button", { name: "Quitter et reprendre plus tard" }).press("Enter");
  const takeUp = page.getByRole("button", { name: "Reprendre la configuration" });
  await expect(takeUp).toBeFocused();
  await takeUp.press("Enter");
  await page.getByRole("button", { name: "Copier le code et ouvrir GitHub" }).press("Enter");
  await expect(page.getByText("Compte octo-example lié.", { exact: false })).toBeVisible();
  await page.getByRole("button", { name: "Continuer" }).press("Enter");
  await expect(step("Étape 4 sur 4 : Choisissez les dépôts de Spillway")).toBeFocused();
  await page.getByRole("button", { name: "Continuer" }).press("Enter");
  await expect(step("GitHub est prêt")).toBeFocused();
  expect(await axeViolations(page)).toEqual([]);
  await page.getByRole("button", { name: "Terminer" }).press("Enter");
  await expect(page.getByRole("button", { name: "Changer d'app" })).toBeFocused();
});

test("GitHub is linked, then a project is created, with the keyboard", async ({ page }) => {
  await linkGithub(page);
  await page.getByRole("link", { name: "Ajouter un projet" }).press("Enter");
  await page.getByLabel("Nom du projet").fill("demo-new");
  expect(await axeViolations(page)).toEqual([]);
  await page.getByLabel("Nom du projet").press("Enter");
  await page.getByRole("button", { name: "Continuer" }).press("Enter");
  await expect(page.getByRole("heading", { name: "Vérifications avant de commencer" })).toBeFocused();
  await expect(page.getByText("Tout est prêt.")).toBeVisible();
  expect(await axeViolations(page)).toEqual([]);
  await page.getByRole("button", { name: "Décrire le projet" }).press("Enter");
  await page.getByRole("button", { name: "Passer, je le ferai plus tard" }).press("Enter");
  await expect(page.getByRole("heading", { name: /Ajoutez la clé de déploiement/ })).toBeFocused();
  expect(await axeViolations(page)).toEqual([]);
  // Nothing of the text or of the picture leaves its place, however narrow the window.
  for (const width of [1280, 800]) {
    await page.setViewportSize({ width, height: 800 });
    const guide = page.locator(".guided-scroll");
    expect(await guide.evaluate((g) => g.scrollWidth - g.clientWidth)).toBeLessThanOrEqual(0);
  }
  await page.getByRole("button", { name: /^Copier la clé et ouvrir GitHub/ }).press("Enter");
  await page.getByRole("button", { name: "Continuer" }).press("Enter", { timeout: 15_000 });
  await expect(page.getByText(/octo-example\/demo-new est cloné sur local/)).toBeVisible();
  await expect(page.getByText(/L'orchestrateur de ce poste gère ce projet/)).toBeVisible();
  expect(await axeViolations(page)).toEqual([]);
});

test("a deployment is left, resumed, and a failed step retried alone; then GitHub is unlinked", async ({ page }) => {
  await linkGithub(page);
  await page.getByRole("link", { name: "Ajouter un projet" }).press("Enter");
  await page.getByLabel("Nom du projet").fill("demo-flaky");
  await page.getByLabel("Nom du projet").press("Enter");
  await page.getByRole("button", { name: "Continuer" }).press("Enter");
  await page.getByRole("button", { name: "Décrire le projet" }).press("Enter");
  await page.getByRole("button", { name: "Passer, je le ferai plus tard" }).press("Enter");
  await page.getByRole("button", { name: "Quitter et reprendre plus tard" }).press("Enter");
  await expect(page.getByText("Il manque une action de votre part.")).toBeVisible();
  expect(await axeViolations(page)).toEqual([]);
  await page.getByRole("link", { name: "Projets", exact: true }).first().press("Enter");
  expect(await axeViolations(page)).toEqual([]);
  await page.getByRole("link", { name: "Reprendre octo-example/demo-flaky sur local" }).press("Enter");
  await expect(page.getByRole("alert")).toContainText("cannot clone");
  expect(await axeViolations(page)).toEqual([]);
  await page.getByRole("button", { name: "Réessayer l'étape 4" }).press("Enter");
  await expect(page.getByText(/octo-example\/demo-flaky est cloné sur local/)).toBeVisible();

  // The same page goes on: the fake client keeps the link.
  await page.getByRole("link", { name: "Configuration" }).press("Enter");
  await page.getByRole("button", { name: "Vérifier le lien" }).press("Enter");
  await expect(page.getByText("Le lien avec GitHub est valide.")).toBeVisible();
  await expect(page.getByText(/^vérifié à/)).toBeVisible();
  await page.getByRole("button", { name: "Délier le compte GitHub" }).press("Enter");
  const question = page.getByRole("alertdialog");
  expect(await axeViolations(page)).toEqual([]);
  await question.getByRole("button", { name: "Délier le compte GitHub" }).press("Enter");
  await expect(page.getByText("Aucun compte GitHub n'est lié.")).toBeVisible();
});

test("the checks of an environment keep their state beside their name", async ({ page }) => {
  await open(page, "#/environments/dev-server-1");
  const line = page.locator("ul.checks li").first();
  const state = (await line.locator(".badge").boundingBox())!;
  const name = (await line.locator("strong").boundingBox())!;
  expect(state.x + state.width).toBeLessThanOrEqual(name.x);
});

test("a workstation without a key gets one with the keyboard, before anything is created", async ({ page }) => {
  await linkGithub(page);
  await page.getByRole("link", { name: "Ajouter un projet" }).press("Enter");
  await page.getByLabel("Nom du projet").fill("demo-no-key");
  await page.getByLabel("Nom du projet").press("Enter");
  await page.getByRole("button", { name: "Continuer" }).press("Enter");
  await page.getByRole("button", { name: "Créer une clé SSH" }).press("Enter");
  await expect(page.getByRole("heading", { name: "Créer la clé SSH de ce poste" })).toBeFocused();
  expect(await axeViolations(page)).toEqual([]);
  await page.getByRole("checkbox", { name: "Créer la clé sans phrase secrète" }).press("Space");
  await expect(page.getByText("Clé utilisable par tout programme de votre session.")).toBeVisible();
  expect(await axeViolations(page)).toEqual([]);
  await page.getByRole("checkbox", { name: "Créer la clé sans phrase secrète" }).press("Space");
  await page.getByLabel("Phrase secrète", { exact: true }).fill("correct horse battery");
  await page.getByLabel("Répétez la phrase secrète").fill("correct horse battery");
  await page.getByLabel("Répétez la phrase secrète").press("Enter");
  await expect(page.getByRole("heading", { name: "Ajoutez la clé à votre compte GitHub" })).toBeFocused();
  expect(await axeViolations(page)).toEqual([]);
  await page.getByRole("button", { name: /^Copier la clé et ouvrir GitHub/ }).press("Enter");
  await page.getByRole("button", { name: "J'ai ajouté la clé, vérifier" }).press("Enter");
  await expect(page.getByRole("button", { name: "Décrire le projet" })).toBeVisible();
});
