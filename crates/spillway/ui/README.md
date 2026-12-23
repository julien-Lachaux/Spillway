# View of the desktop interface

Skeleton of the view of the future desktop application of `spillway`: Vue 3 + TypeScript (no
JavaScript sources), Vite, Vitest, Reka UI for the accessible primitives. The interface is in
French. One screen: the environments and their workspaces, with **fake data**.

Tauri 2 comes later: there is no Rust or Tauri code here, and the Rust build does not use Node.
The view never reaches SSH or the database; it reads a `DataClient` (`src/data/client.ts`), which
the Rust core will implement over the data layer (`specs/spec-ui-data.md`).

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
| `tests/app.test.ts` | each status of an environment (reachable, stale, never read, incompatible, unconfirmed), workspace states, links |
| `tests/accessibility.test.ts` | keyboard order and folding, axe rules that need no browser |
| `tests/contrast.test.ts` | WCAG AA ratios of the colour tokens of `src/theme.css` |

`cargo test` also reads `src/data/fake.json` into the contract types
(`crates/spillway/tests/ui_fake_data.rs`).

There are no end-to-end tests: the Node image has no browser. Contrast is checked on the tokens,
not on the rendered page.
