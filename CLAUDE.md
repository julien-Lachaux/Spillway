# Spillway

A reusable multi-agent dev system, written in Rust: five binaries (`spillway`, `spillway-env`,
`spillway-orchestrator`, `spillway-project`, `spillway-log`) from one repository, with one version.
Each project receives Spillway's managed files (method only: agent definitions and
instructions, hooks) through `spillway-project` (`init`, `sync`, `check`, `upgrade`), with the
Spillway version pinned in a lock file in the project. Updating it is an explicit step,
visible in review. The project keeps its own technology choices and can add an overlay to the
agents without editing the managed files.

- Reply to the operator in French; write code, comments, commit messages and specs in
  English, and the docs in English and French.
- Conventional Commits, with a scope per area (e.g. `vps`).
- Decisions and open questions live in the claude.ai Project "Spillway" (`contexte.md`):
  do not contradict them; ask the operator if you cannot read them.

## Repository layout

- `Cargo.toml` + `crates/`: the Rust workspace (one repo, one workspace, one version;
  five binaries + the `spillway-common` and `spillway-engine` libraries). `.github/`: Spillway's own CI.
  One exception: the design system (`crates/spillway/ui/design-system/`) has its own version and
  changelog; any change of its tokens or components raises it ([how](crates/spillway/ui/README.md#change-the-design-system)).
  Components are written in Vue and follow it: look for an existing one first and build a complex one
  from basic ones; colours, texts, spacings and halos come from the tokens; every state (hover, focus,
  not available, error) is drawn; it works with the keyboard and passes axe. A new shared
  component goes with its entry in `components.json`, its version, its line in the changelog and its story.
  A new or changed screen is first drawn in the operator's mockup, with the real components, and
  developed once they have approved it there. Storybook is the reference of what is developed: the
  screen goes with its story (`crates/spillway/ui/stories/screens/`) and its picture.
- `docs/`: documentation of the software (how to use and run it), whole in English (`docs/en/`) and
  in French (`docs/fr/`), with the same file names. English is the reference. A change of an English
  page goes with its French page, in the same pull request: translate it, then run
  `scripts/docs/check-translations.sh --stamp <page>`; CI refuses a page that is missing or out of
  date. A new page also goes in both `SUMMARY.md`. `README.md` and `README.fr.md` go together too.
  `specs/` and the `CLAUDE.md` files are in English only.
- `specs/`: task specifications, one file per task (`spec-<topic>.md`), handed to the
  implementing model. Specs written before 2026-12-11 stay in the claude.ai Project.
- Nothing else at the root: no loose specs or notes.

## Vocabulary

An **environment** is a machine (remote server or workstation); it hosts **projects**; a
project has **workspaces** (`workspace` in code), one per branch or ticket: worktree, running app and
HTTPS URL. Never say "host" for the machine. See [docs/en/glossary.md](docs/en/glossary.md).

## Areas

- [scripts/vps-dev-setup/](scripts/vps-dev-setup/): Environment setup and workspace tooling (one workspace per branch).
  Self-contained, with its own rules in
  [scripts/vps-dev-setup/CLAUDE.md](scripts/vps-dev-setup/CLAUDE.md).
