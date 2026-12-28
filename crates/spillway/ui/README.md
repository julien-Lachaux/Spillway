# View of the desktop interface

View of the future desktop application of `spillway`: Vue 3 + TypeScript (no
JavaScript sources), Vite, Vitest, Reka UI for the accessible primitives. The interface is in
French, with **fake data** in a browser. Screens: overview, environments, groups, projects,
workspaces, runners, orchestrator, notifications, journal, rules, configuration and documentation, plus tasks and activity
(outside the sidebar),
the form of a new task and the first launch (`#/welcome`). A command palette (Ctrl K), a status
bar and a top bar (back, breadcrumb, notification bell) are on every screen. `g` then a letter goes
to a section; `/` opens the palette, `n` a new workspace, `t` a new task, `?` the list of keys and
`h` the help of the screen.
The configuration screen changes these keys or turns them off. Actions (create, open,
restart or remove a workspace, remove a leftover worktree or URL and test a URL, add, check or
remove an environment, change the mode of the agents of a project, unlink GitHub, create, deploy or abandon a project, create, approve, retry or stop a task, move a
project to another orchestrator, stop or start the orchestrator of one project, turn a rule on or off, test the providers, mark notifications as read) run against the
fake client only in a browser, and none but removing it is offered on an environment that does not
answer. A deletion needs a long press, then a confirmation; a workspace's other actions are under
"⋯" on its row. The first launch is a three-step wizard over the whole window, without the sidebar,
top bar and status bar; its steps can be skipped and resumed.

The Tauri 2 shell is `../src-tauri` ([docs/en/desktop.md](../../../docs/en/desktop.md)): there is no Rust
or Tauri code in this folder, and the workspace's Rust build does not use Node. The view never
reaches SSH or the database; it reads a `DataClient` (`src/data/client.ts`).
Inside the application it is `src/data/tauri.ts`, which invokes the commands of the Rust core
(`crates/spillway-ui-commands`, `specs/spec-ui-data.md`). What waits for the
operator and the projects gathered across environments are computed by the core
(`spillway-ui-data`); the fake client answers with `src/data/derived.json`, which a Rust test keeps
equal to what the core computes from `fake.json` (`SPILLWAY_UPDATE_FIXTURES=1 cargo test -p
spillway --test ui_fake_data` writes it again). `src/model.ts` words the issues; the curves show the
alert thresholds of the configuration (85 % by default). `src/keys.ts` holds the default keys, and
`src/data/task-values.json` the task types and agents, which a Rust test keeps equal to the
journal's. Navigation uses the URL fragment (`src/route.ts`).

The documentation (`src/documentation/`) comes from [docs/](../../../docs/): the guide and the
glossary are built into the view, in English and French, and read without a network; the reference is
opened in the browser by the core, which alone holds the address of the site. `markdown.ts` reads
only the Markdown these pages use, and never as HTML: a test refuses a page that uses more. The help
panel opens beside the screen on the page `topics.ts` gives it; "Que faire ?" after an error looks it
up in the tables of `docs/en/guide/troubleshooting.md`.

Grids follow the room of the content area (`main`, the CSS container `content`), never the width of
the window: a grid short of room takes fewer columns (`repeat(auto-fit, minmax(min(100%, …), 1fr))`
and `@container content` queries), and no text leaves its block. Window media queries are for the
shell only (sidebar, height of the page).

Storybook is the reference of the interface as developed (a new screen is approved in a mockup first), and the
design system that of colours and sizes. Its tokens (colours,
fonts, text styles, spacings, sizes, radii, halos) are written in one place,
`design-system/spillway.tokens.json`, in the Design Tokens format 2025.10 (DTCG); Style Dictionary, a
development dependency, generates `src/tokens.css` from it. The rules of the elements are in
`src/theme.css`, which writes no colour. The
pink that is drawn (`--color-brand`: borders, focus, halos) is not the one that is read
(`--color-accent`). The logos of `src/assets` are the final files of the brand: use them as they are. The
text is 13 px IBM Plex Sans and Mono; Rubik, the brand's own, is only for the title of the first launch.
All three (SIL Open Font License 1.1) are bundled from the `@fontsource` packages: nothing is loaded
from elsewhere. The licence of each is part of the built application,
which shows it under Configuration, Versions (`src/components/FontLicences.vue`).

Hover and focus effects are set by element in `src/theme.css`: a framed control has
a halo of its own colour (`--glow`: red for a deletion), a button that is a picture alone (class `picture`)
has no frame and its picture lights up, a link an underline, a text button (class `ghost`) turns pink, a navigation entry shows its
rail, an entry of a screen's sub-menu turns pink. A state is a sign and a label in its colour, without
a frame; a warning and an error are two drawings (`src/assets/sign-*.svg`, `StateSign.vue` outside a badge). A new control takes one of these; `primary` and `danger` mark the two other frames. Write `BaseButton`, `ToggleSwitch`, `StatePill`, `BaseCard`, `KpiTile`, `BaseBanner`, `FormField`, `TextInput`, `SelectBox`, `CheckBox`, `ChoiceCard`, `DataTable`, `TabGroup`, `GaugeBar` and `EmptyState`, not their elements and classes: a test refuses them in the views.

## Change the design system

It has its own version, independent of Spillway's, in `$extensions.spillway.version` of the tokens:

1. Edit `design-system/spillway.tokens.json`. A colour is written twice, as components and as `hex`; a
   test compares them. A tint or a halo takes the components of an opaque token: its CSS then follows
   that token. `$extensions.spillway.css` is the name in CSS, `null` for a token that no rule reads.
   The group `main` holds the main colours that can be chosen: each token there replaces, once its colour
   is chosen, the one of the same name in CSS. A new one goes in `accents` (`src/display.ts`) too.
2. Raise the version: major for a token removed or renamed, minor for one added, patch for one adjusted.
   Add its entry to `design-system/CHANGELOG.md`.
3. `npm run tokens` writes `src/tokens.css`: never edit that file.

Each component has its own version and status (`stable`, `experimental`, `deprecated`) in
`design-system/components.json`, with its Vue files, the elements and classes of its rules in
`src/theme.css`, what it is made of and how to use it. After a change of one of these files or rules:

1. Raise the version of the component there and in the `tags` of its story, and the version of the
   design system: major for a component removed or renamed, minor for one added, patch for one
   adjusted.
2. Add the line `- <component> <version>: <what changed>` to the new entry of the changelog: its page
   shows it as its history.
3. If it looks different, take its new pictures ([below](#end-to-end-tests)).

CI refuses a `tokens.css` that differs from its source (`tests/tokens.test.ts`), and a change of the
tokens or of a component without its version and its entry (`design-system/check-version.ts`, which
compares the view with that of the target branch).

## Storybook

`stories/` shows the design system: the brand guide (`stories/brand/`, in French and in English, which
reads the tokens and the final logos) and a page per component (`stories/components/`), in two
families. A basic component contains no other; a complex one is made of basic ones, which its page
names. The stories use the components and the classes of the application: nothing is copied. The
examples are generic (`demo-site`, `example.com`), never a real name, address or project.

`stories/screens/` shows the screens, whole: `App.vue` over the fake client, at an address, so without
Tauri nor the network. `scenarios.ts` cuts five situations out of the fake data: normal, an environment
that does not answer, another version, no data, first launch. A story can also do what the operator
does (`then`) to stop at a step of a guided screen. Its picture is taken at 1280×800, at 800×600 with
the tag `small-window`, or at 640×400 with `zoomed-window`. A new screen, or a new state of one,
comes with its story.

Storybook is a development dependency: neither the view nor the binaries contain it, and its
telemetry is off. `npm run storybook:build` writes it to `storybook-static/`. To work on it, with
`$work` and `$image` of the next section:

```bash
podman run --rm -it --userns=keep-id --cap-drop=all --security-opt=no-new-privileges \
  -v "$PWD:$work" -v "$PWD/../../../docs:/repo/docs:ro" -w "$work" -e HOME=/tmp -p 127.0.0.1:6006:6006 "$image" \
  npm run storybook -- --ci --host 0.0.0.0
```

The documentation site publishes it, one copy per version of the design system
(`scripts/docs/design-system.sh`): each is built again from the last commit that had this version, so
nothing built is kept in Git.

## Run it

Everything runs in the official Node image, so nothing of the machine but this folder is visible to
the packages, with `docs/` read-only: the guide is part of the view. From this folder, with rootless
Podman:

```bash
work=/repo/crates/spillway/ui
image=docker.io/library/node@sha256:fc3d17e5f2086c620cceb5410af6a7b1e44e6e3079865fbd991101784c896fe6
run() {
  podman run --rm --userns=keep-id --cap-drop=all --security-opt=no-new-privileges \
    -v "$PWD:$work" -v "$PWD/../../../docs:/repo/docs:ro" -w "$work" -e HOME=/tmp "$image" "$@"
}
run npm ci
run npm run tokens   # after a change of the design system
run npm run typecheck
run npm test
run npm run build
```

To look at it in a browser, publish the development server on this machine only:

```bash
podman run --rm -it --userns=keep-id --cap-drop=all --security-opt=no-new-privileges \
  -v "$PWD:$work" -v "$PWD/../../../docs:/repo/docs:ro" -w "$work" -e HOME=/tmp -p 127.0.0.1:5173:5173 "$image" \
  npm run dev -- --host 0.0.0.0
```

## Packages

From the public npm registry only, with exact versions and a committed lockfile. `.npmrc` sets
`ignore-scripts=true` (no package needs its install script) and `min-release-age=7`: a version
published less than 7 days ago is not picked.

## Tests

| File | What it checks |
| --- | --- |
| `tests/<screen>.test.ts` | each screen: what it shows for reachable, old, unknown and missing data |
| `tests/tauri.test.ts` | the commands the Tauri client invokes, and their failures |
| `tests/accessibility.test.ts` | keyboard order of every screen |
| `tests/documentation.test.ts` | the pages of the guide, their links, the search, the section and the help panel |
| `tests/tokens.test.ts` | `src/tokens.css` is up to date, and what each kind of token becomes in CSS |
| `tests/design-version.test.ts` | the version that a change of the tokens or of a component asks for |
| `tests/design-components.test.ts` | the list of components: its files, rules and stories exist, in both languages |
| `tests/base-components.test.ts` | the button, the switch, the pill, the card, the tile and the banner of the design system, and that every view uses them |
| `tests/scenarios.test.ts` | the five situations of the stories of the screens |
| `tests/contrast.test.ts` | WCAG AA ratios of the colour tokens of `src/tokens.css`, and no colour written elsewhere |

In jsdom, each screen is also checked with the axe rules that need no browser.

`cargo test` also reads `src/data/fake.json` into the contract types
(`crates/spillway/tests/ui_fake_data.rs`).

## End-to-end tests

`e2e/` drives the built view in Chromium and WebKit, in the official Playwright image: every
screen (with every axe rule, contrast included), navigation, the `g` shortcuts, a silent
environment, the confirm dialog, the command palette, the new task, the move of a project, the
rebinding of a key, adding an environment, linking GitHub, creating a project and the
keyboard, the actions on workspaces, leftovers and environments, the pointer gestures of `fixtures.ts`
(drag, rest, animations: `helpers.spec.ts`), and the hover and focus state of
each kind of clickable element on every screen (`hover.spec.ts`), and the grids at several content widths, a 200 %
zoom included, with no text out of its block (`layout.spec.ts`). A test also fails on a page error or a request
to anywhere but the view. They run without network, after `npm ci` and the build above:

```bash
work=/repo/crates/spillway/ui
e2e=mcr.microsoft.com/playwright@sha256:34fd38488e4367bb217f88795119f8f07eb2822ee8684d7f24d3430945319bbe
podman run --rm --network=none --userns=keep-id --cap-drop=all --security-opt=no-new-privileges \
  -v "$PWD:$work" -v "$PWD/../../../docs:/repo/docs:ro" -w "$work" -e HOME=/tmp -e E2E_SHOTS=e2e-shots "$e2e" npm run e2e
```

`E2E_SHOTS` is optional: a folder for a screenshot of every screen. The image's tag
(`v1.66.0-noble`) must match the version of `@playwright/test`: change both together, here and in
the CI. Neither browser is the webview of the application, and the Tauri commands are not reached.

`e2e-storybook/` opens every story of `storybook-static/` in Chromium: it refuses an accessibility
problem (axe) and a story that no longer looks like its picture (`e2e-storybook/pictures/`), checks
that every page is shown, and walks the guided screens with the keyboard alone (`keyboard.spec.ts`). After `npm run storybook:build`, use the command above with
`npm run e2e:storybook`, and `-- --update-snapshots` to take the new pictures of a change that is
wanted. Take them in this image only: another one draws the text differently. When CI refuses a
picture, it keeps the new one in the artifact `stories`.
