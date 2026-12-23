# View of the desktop interface

View of the future desktop application of `spillway`: Vue 3 + TypeScript (no
JavaScript sources), Vite, Vitest, Reka UI for the accessible primitives. The interface is in
French, with **fake data** in a browser. Screens: overview, environments, projects, workspaces, runners,
orchestrator, tasks, activity, journal and configuration; `g` then a letter goes to a section, and
the configuration screen turns these shortcuts off. Actions (remove a workspace, check an
environment, approve, retry or stop a task, mark a notification as read) run against the fake
client only, and none is offered on an environment that does not answer.

The Tauri 2 shell is `../src-tauri` ([docs/desktop.md](../../../docs/desktop.md)): there is no Rust
or Tauri code in this folder, and the workspace's Rust build does not use Node. The view never
reaches SSH or the database; it reads a `DataClient` (`src/data/client.ts`).
Inside the application it is `src/data/tauri.ts`, which invokes the commands of the Rust core
(`crates/spillway-ui-commands`, `specs/spec-ui-data.md`). What waits for the
operator and the projects gathered across environments are computed by the core
(`spillway-ui-data`); the fake client answers with `src/data/derived.json`, which a Rust test keeps
equal to what the core computes from `fake.json` (`SPILLWAY_UPDATE_FIXTURES=1 cargo test -p
spillway --test ui_fake_data` writes it again). `src/model.ts` words the issues and holds the 85 %
alert thresholds the curves show. Navigation uses the URL fragment (`src/route.ts`).

Colours are those of the validated prototype, as tokens of `src/theme.css`. Its fonts are remote
ones: the system font stack is used instead.

## Run it

Everything runs in the official Node image, so nothing of the machine but this folder is visible to
the packages. From this folder, with rootless Podman:

```bash
image=docker.io/library/node@sha256:fc3d17e5f2086c620cceb5410af6a7b1e44e6e3079865fbd991101784c896fe6
run() {
  podman run --rm --userns=keep-id --cap-drop=all --security-opt=no-new-privileges \
    -v "$PWD:/work" -w /work -e HOME=/tmp "$image" "$@"
}
run npm ci
run npm run typecheck
run npm test
run npm run build
```

To look at it in a browser, publish the development server on this machine only:

```bash
podman run --rm -it --userns=keep-id --cap-drop=all --security-opt=no-new-privileges \
  -v "$PWD:/work" -w /work -e HOME=/tmp -p 127.0.0.1:5173:5173 "$image" \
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
| `tests/contrast.test.ts` | WCAG AA ratios of the colour tokens of `src/theme.css` |

Each screen is also checked with the axe rules that need no browser.

`cargo test` also reads `src/data/fake.json` into the contract types
(`crates/spillway/tests/ui_fake_data.rs`).

There are no end-to-end tests: the Node image has no browser. Contrast is checked on the tokens,
not on the rendered page.
