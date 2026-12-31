# The desktop application

[Français](../fr/desktop.md)

The Tauri 2 shell (`crates/spillway/src-tauri`, package `spillway-desktop`) is one window that shows
the view (`crates/spillway/ui`) and runs the commands of `spillway-ui-commands`
([spec](../../specs/spec-ui-data.md)). [Releases](releases.md) ship it for Linux and Windows, on
x86_64 and ARM64; it can also be built from the sources.

It is its own Cargo workspace with its own `Cargo.lock`: it needs the system webview, which the
root workspace must not require. Nothing run at the root builds it. A test of `spillway-ui-commands`
checks its list of commands, its permissions, its content security policy and its version.

## What the window can do

- It shows the view embedded in the binary. There is no development server, no remote content, and
  it cannot navigate elsewhere or open another window.
- It can invoke the commands of the interface and nothing else: `capabilities/main.json` lists one
  permission per command. Of Tauri itself, it can only move, reduce, maximize and close its window, and
  change its zoom.
- "Ouvrir" on a workspace hands its web address to the browser of the workstation (`xdg-open`,
  `open` or `rundll32`, which must be on the `PATH`). So does any other link to a web page: it opens
  in the browser, never in the window. Only a plain web address goes there: `http` or `https`, and
  no user part (`https://github.com@other.example`) that would hide the site. An alert of the system
  says when a link could not be opened.

## Finding your way

- The window has no frame of the system: the bar at the top is its title bar. Drag it by its empty room,
  double click it to maximize, and use the three buttons at its right end to reduce, maximize or restore, and
  close. Closing behaves as before: the application may stay in the notification area.
- The sidebar lists the sections, each with its keys. Drag its right edge to size it, down to its icons
  alone; a double click on the edge brings back the usual width. With the focus on the edge (`Tab`), the
  arrows resize it, `Home` keeps the icons only, `End` widens it fully, and `Enter` switches between the icons
  and the width before. The next start finds it as you left it. A narrow window starts on the icons.
  The button at the top left of the menu, or `Ctrl B`, hides it altogether. Rest the pointer on the left edge
  of the window and it comes back over the screen, then leaves with the pointer or `Escape`; the same button
  keeps it shown. "Afficher le menu" brings it back too, with `Tab` or on a screen without a mouse.
  Tasks are a tab of "Orchestrateur"; "Activité" is reached from the palette.
- The arrows at the top of the menu go back one screen and forward again; detail screens show the section
  they belong to.
- A new task and a new environment are dialogs over their list; "Annuler" or Escape goes back.
- Workspaces have no section of their own: the page of a project lists its own, the page of an environment
  those it holds. A task creates its workspace. "Supprimer les ateliers fusionnés" removes those whose
  pull request is merged and that hold nothing else.
- A screen about an environment that does not answer, or speaks another contract, says so above
  its content, with what to do.
- What waits for you has the colour of what it asks for, on the overview and in the notifications: red for a
  failure, yellow for a permission to give or something to watch, blue for a review or a publication of
  code, pink for commands to approve. A screen reader says the same in words.
- The bell lists the latest unread notifications: what still needs you, and what has ended (failed
  runs, finished tasks, merged pull requests, updates). "Notifications" lists them all, and marks each
  one read or unread. The status bar sums up each environment and the
  tasks, and ends with the client's version.
- The palette lists actions, screens, environments, projects, workspaces, tasks and documentation by
  category; typing the name of a category shows all it holds.
- Keys: `Ctrl K` or `/` for the palette, `g` then a letter for a section, `t` for a new task,
  `h` for the help of the screen, `?` for the list of keys, where all but `Ctrl K` can be changed.
  `Ctrl` and the wheel, `Ctrl +` and `Ctrl −` zoom in and out from any screen, `Ctrl 0` goes back to 100 %.
  `Alt ←`, `Alt →` and `F5` go back, forward and read the data again. The arrows move inside a row's "⋯".
- At the top of the menu are back, forward and "Actualiser", then "Chercher ou agir", which opens the palette.
- "Orchestrateur" starts and stops the one of this workstation, which runs until the application quits. It
  has the tabs "Tâches", "Projets" (move a project) and "Processus". A task's page
  links its card, its pull request and the workspace where the work can be tried.
- A reviewed task has a "Publier…" button. A window sums up what will be sent (repository, branch,
  commits, reviewed commit) and says when the repository is public. The page then follows the
  [publication](orchestrator.md#publication) step by step, and says what to do when it stops.
- A new task recalls the models of its level, read from this workstation's `routing.toml`; the
  matrix picks one, there is no manual choice. A level 5 task can be validated as it is created. A
  task that waits for the highest level can be approved, or moved to the level below. On a remote
  orchestrator, approving asks for the [operator key](#approving-commands).
- "Aperçu" leads to a new task and shows each project's orchestrator. "Journal"
  filters by environment, project, agent, type and severity. It shows the
  attempts of the agents, the passes of the rules, and what changed in workspaces, environments and
  projects. Those last changes are noticed by this application when it reads the environments: one made
  while it was closed is dated when it opens. A deploy key found revoked by a check
  appears in "À traiter".
- "Règles" shows, for one project, what starts each rule, what it launches and where, with a switch
  per environment and the history of its passes. Rules are written in the project
  ([`.spillway/rules.toml`](spillway-project.md#rules)); only the switches change here. The name of
  an agent leads to its row on the page of the project, which lists its agents and why each is on.
- "Commandes à approuver" is reached from "À traiter", the page of a workspace, or the palette: see
  [below](#approving-commands).
- "Configuration" has one page per rubric. "Limites" sets the workspaces and runs an environment
  takes at once; "Seuils d'alerte" can give an environment thresholds of its own. "Affichage" zooms the
  whole window, from 80 to 200 %, and sets its main colour among seven; the next start keeps both. A state
  that would be taken for the colour chosen changes its own; the logo stays pink.
- The name of a branch opens its page on GitHub, on the page of a workspace, on that of a task and in
  "Restes sans application". Where the name opens the workspace, "GitHub" is beside it. A branch that
  GitHub does not have says so, and one of another forge stays a text.
- The page of a workspace says what became of the pull request of its branch (draft, open, merged or closed)
  with a link to it, and so does the table of the workspaces of a project. For work done by hand, "Créer une
  pull request…" opens one after a summary: the commits, the files that will not leave because no commit
  has them, and a warning when the repository is public or the branch changes its GitHub workflows, which
  may run with its secrets as soon as it is sent. Only the commit of the summary is sent, from this
  workstation and with your access to GitHub; nothing had it reviewed, and Spillway never merges. When your
  app may not open pull requests, "Créer sur GitHub" opens GitHub's own page. A task publishes its own work:
  nothing is offered here until it is done or has failed.
- A workspace has the tabs "Informations" and "Journaux". The page of an environment or a project
  checks a deploy key on request; the rotation command is shown, not run.
- "Documentation" holds the guide and the glossary, in English and French: they are part of the
  application and read without a network. The other pages open in the browser, on the documentation
  site. "Aide" opens the page about the screen beside it, and Escape closes it; "Que faire ?" after
  an error opens the page that explains it.
- "Versions" also shows the licence of the bundled fonts (IBM Plex and Rubik, SIL OFL 1.1), which
  the executable carries.
- The first launch is a three-step wizard over the whole window (environment, GitHub, project). It
  opens while nothing is set up, until "Terminer". Each step can be skipped and resumed. Closed before
  the end, the application opens again at the step where you stopped, as long as there is no project.

## How fresh the data is

The window reads everything again every minute while it is visible, and at once when you come back to it
after more than 30 seconds. The workspaces, the orchestrator and the tasks of the workstation, which need no
connection, are read every 5 seconds, and each time you come back to the window: what changed there shows
without waiting for the minute. What is shown stays until the answer, the time of the last full reading is at
the top, and the menu has an "Actualiser" button to read at once. The settings and the model providers are read
again by that button, and every minute while "Configuration" is open.

## Alerts, icon and background

"Configuration > Notifications et zone de notification" chooses what the system is told, and tests
it. The application reads the environments every 2 minutes for that, window closed or not.

- It also asks GitHub every 10 minutes what became of the open pull requests of the tasks, whatever you
  chose here. Merged, the task ends; closed without merge, it waits for you in **À traiter**. It never
  merges, and an answer that does not come changes nothing.
- An alert says what happened and names the environment or the project, never a title, a branch, a
  command or a message: it can be shown on a locked screen. The detail is in the window.
- When a command waits for your approval, the alert names the environment only. It comes once for the
  same command, and again when its content changes. "Une commande attend votre accord" turns it off;
  the command stays in **À traiter**.
- The icon of the notification area shows how many tasks are at work and what waits for you. Its menu
  opens the window, pauses the alerts until the application ends, and quits.
- Closing the window leaves the application in the background while the icon is shown. Without the
  icon, closing quits. **GNOME shows no icon without an extension** (such as AppIndicator); on Linux
  the icon also needs `libayatana-appindicator3`.
- Quitting while a task is under way asks first, even when its agent has not started yet: let it finish (the
  application stays open), or stop it and quit. The same from the menu of the icon. A task that waits for you
  (approval, decision, publication) asks nothing. If an agent cannot be stopped, the window says why and still
  lets you quit. Nothing asks when the session of the computer ends.
- Launching the application again brings back the window of the one that runs.
- On Windows, the application writes its display name in the registry of the current account, without
  which the system drops its alerts. There is no uninstaller: after deleting the application, remove
  the key in PowerShell:

  ```powershell
  Remove-Item "HKCU:\Software\Classes\AppUserModelId\dev.spillway.desktop"
  ```

## Setting up from the window

The application adds an environment, links and unlinks GitHub, and creates or deploys a project, as
the command line does ([spec](../../specs/spec-ui-data.md#setting-up-environment-github-link-project)).

- **Ajouter un environnement** takes the address and the roles of the machine, tests the connection,
  shows where the address really leads and the fingerprint of the host key, and adds the machine once
  you confirm it. The roles replace those the machine has: when this would remove some, or when they
  cannot be read, the window names them and waits for you to choose between replacing and keeping them.
- The page of an environment changes its roles (**Modifier les rôles**), its runner (**Modifier le
  runner**) and its Git identity (**Configurer**). The e-mail addresses are sent to the environment
  and never shown again.
- **Votre GitHub App**, in the first launch, the linking page and **Configuration > GitHub**, is set
  up in [four guided steps](guide/github.md): create [your app](projects.md#your-github-app-once),
  give its client id, link your account, install the app. Each step is checked, and the setup can be
  left and resumed.
- **Configuration > GitHub** shows the linked account and unlinks it. Unlinking erases the tokens of
  this computer only; the page says how to revoke the access on GitHub.
- **Créer un projet** and **Lier un dépôt existant** ask what and where, then check everything the
  deployment needs before anything is created: the programs of this computer, the release to pin,
  your Git access to GitHub, the permissions of your app, and room on the environment. What is
  missing comes with what repairs it. The list of repositories holds those the GitHub App has access
  to, and whether each has `.spillway/`. The page of a project on GitHub leads there too.
- **The SSH key of this computer**, which Git shows to GitHub, is created by those checks when there
  is none (`~/.ssh/id_ed25519`), then the window guides you to add it to your GitHub account. An
  existing file is never replaced. When only the private key is there, its public half is written
  again next to it.
  - The passphrase is your choice. **Without one, any program that runs under your account, agents
    included, can push to your repositories with the key.**
  - With one, it is asked once each time the application is opened, at the first access to GitHub.
    It stays in the memory of the application. The key can also be in `ssh-agent`: nothing is asked
    then. The connections to the environments do not use this passphrase: for them, load the key in
    `ssh-agent`.
  - Inside the application, `ssh` asks the application and no longer another window of your system.
    On Windows it takes the OpenSSH of the system, 8.4 or later; on macOS, load the key in
    `ssh-agent`.
- A new project is then [described](guide/start.md#describe-the-project): your idea, the answer of a
  model you ask yourself, the points left to you, the agents that follow. The repository is created
  at the end. What you type stays on this computer until then, in `briefs.json` of the
  client's state folder; a text that seems to hold a secret is not kept. The definition of an
  existing project is written or completed the same way, by a pull request.
- A deployment shows the state of each step. The deploy key is the only one done by hand: the
  application copies it, opens the page of GitHub and sees when it is added. A failed step can be retried alone. A deployment that
  stopped is listed to be resumed or abandoned; abandoning removes it from the list only, and undoes
  nothing on GitHub or on the environment. Stay on the page while it runs: leaving lets the current
  step finish and starts no other.
- The page of a project reads its repository on GitHub when it opens, and on request. **Règles
  GitHub** compares each ruleset with the one the project expects
  ([`[[github.rules]]`](../../specs/spec-project-definition.md#expected-github-settings-github)): in
  red when it is missing or disabled, in orange when it differs. Of the status checks, Spillway
  requires the two reviews only (pull request and security), which the CI of the project runs and
  reports under the names the project gives them (`[github.reviews]`); the others are shown without
  being compared. Who may bypass a ruleset is never
  visible to Spillway. **Terminer les réglages** goes through what is left, one step at a time: the
  access of the app, the deploy key, the rulesets and the default branch. Spillway writes the files
  to import and opens the right page; it never changes these settings itself.
- **Revues exigées**, on the page of a project, names the two jobs of the CI that review its pull
  requests and its security, and says when the CI has no such job. **Choisir** lists the jobs read in
  `.github/workflows`, on the default branch; those that cannot be required are listed with the
  reason (a name known only when the job runs, a workflow that does not run on every pull request, a
  name used twice). The choice opens a pull request on `.spillway/project.toml`, with the Git access
  of this workstation, and applies once it is merged. The ruleset on GitHub still requires the former
  names then: update it too. Spillway does not judge the `branches` filters nor the `if` of a job,
  and does not list a CI other than GitHub Actions: name its two checks in `[github.reviews]` by hand.
- **Changer**, beside the group of a project, moves its clone on every environment, or on none. It is
  refused while the project has workspaces or an orchestrator manages it, and the commands that were
  approved are to be approved again.
- **Changer**, beside the mode of the agents, asks for another mode by a pull request: the default
  branch is never written, and no other choice is offered while one waits for its review
  ([agent mode](projects.md#agent-mode)).

It runs
`ssh` and `ssh-keygen` for an environment, `curl` and the system keychain for GitHub, and `git` and
`spillway-project` to adopt Spillway. The system's programs must be on the `PATH` of the application.
Spillway's own are looked for beside the application, then in its own folder
(`~/.local/share/spillway/bin`, `%LOCALAPPDATA%\spillway\bin` on Windows), in `~/.local/bin`, and on
the `PATH`. One that another account could have written is not run, and `spillway-project` must be at
the version of the application: when it is missing, the application offers to install it in its own
folder, from the release of its version, checked against the checksums.

What fails is kept in `errors.log`, beside the database of the interface: the command, its code and
its message, never its arguments.

## Approving commands

A command of a project is launched only once [approved](spillway-env.md#approval-of-project-commands),
with the content of the files it covers. "Commandes à approuver" lists what waits on every
environment that answers: the command, its files, and what changed since you last approved it from
this computer, or the whole content. Read it, then approve one command or all of them. If anything
changed in the meantime, nothing is approved.

On a remote environment, this uses the key of your
[operator account](../../scripts/vps-dev-setup/README.md#operator-account):

- the key is `~/.ssh/spillway_operator`, the account `spillway-operator`, at the address the
  environment already has. Another key or account goes in `ui.toml`, next to `environments.toml`:

  ```toml
  [approvals]
  user = "my-operator"
  key = "/home/me/.ssh/my_operator_key"
  ```

- its passphrase is asked once per batch, then forgotten. It is never written, logged, or given to
  another program than `ssh`;
- turning on a [rule](orchestrator.md) of a remote orchestrator asks for it too. Turning one off
  never does;
- so does approving the [highest level](orchestrator.md#approving-the-highest-level) of a task of a
  remote orchestrator. The window names the repository: the approval is for this task in it, and the
  orchestrator takes it into account within a minute.

**Give this key a passphrase, and never put it on an environment.** On Windows, the
application can ask for the passphrase only with the OpenSSH of the system, 8.4 or later (`ssh -V`
says `OpenSSH_for_Windows`): with an older one, update it, or use `ssh-agent`. On macOS, use
`ssh-agent`.

**Configuration > Approbations** can use `ssh-agent` instead, off by default. While the key is
loaded, every program of your account can use it, an agent that runs there included. Load it with
`ssh-add -c` (each use is confirmed) or `ssh-add -t 15m` (forgotten after 15 minutes), and run the
agents of this computer under another account.

On the workstation, which has one account, no key is asked: there an approval is a reminder to read,
not a protection against an agent of the same account. The screen says so whenever a command of the
workstation waits.

## From a release

| System | File |
| --- | --- |
| Linux x86_64 | `spillway-desktop` |
| Linux ARM64 | `spillway-desktop-aarch64-unknown-linux-gnu` |
| Windows x86_64 | `spillway-desktop-x86_64-pc-windows-msvc.exe` |
| Windows ARM64 | `spillway-desktop-aarch64-pc-windows-msvc.exe` |

It is one executable with no installer. Nothing updates it: download the next release's file. It
needs the programs listed above and the system's webview:

- Windows: the WebView2 runtime, part of Windows 11 and of up-to-date Windows 10.
- Linux: WebKitGTK 4.1, in the package `webkit2gtk4.1` on Fedora and `libwebkit2gtk-4.1-0` on
  Debian or Ubuntu.

The licences of the software it holds are in `THIRD-PARTY-LICENSES.txt`, in the same release.

Check the file against `checksums.txt`, whose [minisign signature](releases.md) covers it, with
[minisign](https://jedisct1.github.io/minisign/) 2 or later and the three files in one folder. On
Linux, with the name of your file:

```bash
minisign -V -p spillway-release.pub -m checksums.txt -x checksums.txt.minisig
grep ' spillway-desktop$' checksums.txt | sha256sum --check --strict && chmod +x spillway-desktop
```

On Windows, in PowerShell. The file has no Windows (Authenticode) signature, so Windows may warn
before running it:

```powershell
minisign -V -p spillway-release.pub -m checksums.txt -x checksums.txt.minisig
Get-FileHash .\spillway-desktop-x86_64-pc-windows-msvc.exe -Algorithm SHA256
```

`spillway-release.pub` is the public key, from the operator. The trusted comment that minisign
prints must name the release's version, and the hash must be the one of the file's line in
`checksums.txt` (letter case aside).

## Build on Windows

Needed once:

- Rust 1.92 or later, from [rustup](https://rustup.rs), with the MSVC toolchain;
- the Visual Studio Build Tools, workload "Desktop development with C++";
- the WebView2 runtime (part of Windows 11 and of up-to-date Windows 10);
- Node.js 24 with npm;
- the OpenSSH client (the Windows optional feature), to reach the environments. Without it, or when
  a terminal such as Git Bash started an `ssh-agent` (`SSH_AUTH_SOCK` is set), Spillway takes the
  first `ssh` of the `PATH`.

Then, in PowerShell, from the repository:

```powershell
cd crates\spillway\ui
npm ci
npm run build
cd ..\src-tauri
cargo build --release --locked
.\target\release\spillway-desktop.exe
```

`npm ci` installs the exact versions of the lockfile and runs no install script (`.npmrc`). The view
is embedded at compile time: after changing it, run both builds again.

The application reads `%APPDATA%\spillway\` (`environments.toml`, `github.toml`, `ui.toml`) and keeps its database
in `%LOCALAPPDATA%\spillway\client\ui.sqlite`. Environments are added in the application or with
`spillway env add` ([environments](environments.md)); build the client with
`cargo build --release --locked -p spillway` at the root.

Linking GitHub keeps the tokens in Windows Credential Manager, as a generic credential named
`spillway:github` of the signed-in user, kept on this computer (it does not roam). It needs `curl`
(part of Windows). A sign-in without a credential set, such as some SSH sessions, is refused. The
client's state (the GitHub lock, the deployments) is in `%LOCALAPPDATA%\spillway\client`. The
application has been started and gone through on Windows, without GitHub, a key or an environment that
answers: those have not been tried there yet.

## Build on Linux

On Debian or Ubuntu, install the libraries of the webview (as an administrator):

```sh
sudo apt-get install build-essential libwebkit2gtk-4.1-dev libxdo-dev libssl-dev \
  libayatana-appindicator3-dev librsvg2-dev libdbus-1-dev
```

Then the same steps, with `/` in the paths.

## On a machine without these libraries

`cargo check` and `cargo clippy` link nothing: the shell can still be type-checked with a folder of
empty `.pc` files (`Name`, `Description` and a high `Version`, nothing else), one per library the
build scripts ask for (they name it when they fail), given in `PKG_CONFIG_PATH`. Nothing can be
linked or run that way, tests included.

## Dependencies

`tauri` and `tauri-build` are pinned to an exact version. On Linux the alerts, and a second launch that
shows the window of the first, go through the `dbus` crate `tauri` already uses;
`tauri-winrt-notification`, `winreg` and `windows-sys` are for Windows only. CI runs `cargo deny` on both lockfiles
with `.github/deny.toml`.

The shell's `Cargo.lock` also locks the dependencies of the workspace crates it uses, so a change
in the root `Cargo.lock` can make it stale. CI checks it first. To refresh it, adding only what is
missing, then check it (from the root):

```sh
cargo metadata --format-version 1 --manifest-path crates/spillway/src-tauri/Cargo.toml > /dev/null
cargo metadata --locked --format-version 1 --manifest-path crates/spillway/src-tauri/Cargo.toml > /dev/null
```
