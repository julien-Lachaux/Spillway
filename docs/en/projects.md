# Creating and deploying a project

[Français](../fr/projects.md)

`spillway github` and `spillway project` run on the workstation. The GitHub tokens stay there,
in the system keychain ([`secret-tool` and a keychain](guide/start.md#the-keychain-on-linux) on Linux, the login keychain on macOS, Credential Manager
on Windows; other systems are not supported). An environment only receives a deploy key of one repository, which you add
on GitHub by hand.

## Your GitHub App (once)

Spillway links through a [GitHub App](https://docs.github.com/en/apps) that you create. Spillway
ships none, and none is shared: the owner of an app can act on the repositories it is installed on,
so yours must belong to you. It needs no private key, no client secret and no webhook.

1. Run `spillway github app` and open the address it prints, or use **Configurer GitHub** in the
   application: the form is filled in, permissions included. By hand: your picture >
   **Settings** > **Developer settings** > **GitHub Apps** > **New GitHub App**.
2. **GitHub App name**: any free name, 34 characters at most.
3. Select **Enable Device Flow** (the address cannot do it).
4. Keep **Expire user authorization tokens** selected (Spillway refuses tokens that never
   expire).
5. Check the rest: **Homepage URL** may be any, **Callback URL** stays empty, **Webhook > Active**
   is cleared.
6. **Repository permissions**, and nothing else:

   | Permission | Access | Used for |
   |---|---|---|
   | Metadata | Read-only (set by GitHub) | listing and reading repositories |
   | Contents | Read-only | whether a repository has `.spillway/`, and its definition |
   | Repository creation | Read and write | creating a repository (`project create`) |
   | Pull requests | Read and write | opening the pull request of a reviewed task or of a change of the definition, reading its state |

7. **Where can this GitHub App be installed?**: **Only on this account**. To create or deploy in an
   organisation, create the app there, in the organisation's settings.
8. **Create GitHub App**, and copy its **Client ID** (not the App ID). It is not a secret.
9. **Install App** (left menu): install it on all repositories or the chosen ones. Repositories it
   has no access to are not listed.
10. Save the client id on this workstation:

    ```bash
    spillway github app --client-id <client id>
    ```

It is kept in `github.toml`, next to `environments.toml`. `SPILLWAY_GITHUB_CLIENT_ID` wins over it,
and `--client-id` of `link` over both.

Leave `Administration` on **No access**: it would also allow deleting those repositories, for
whoever reads the keychain of this account. The only writes Spillway sends are a repository
creation and the opening of a pull request. Without `Repository creation`, everything works except
`project create`.

Deploy keys are added by hand: adding one through the API would need `Administration: write`.

After changing the permissions of the app, accept them on each installation: **Settings** >
**Applications** > **Installed GitHub Apps** > **Configure**.

## Linking

```bash
spillway github link
spillway github status
spillway github repos                   # those of the installations, and whether each has .spillway/
spillway github unlink                  # erases the tokens here; deploy keys stay
```

The access token lasts 8 hours and is renewed by itself with the refresh token (about 6 months,
replaced at each use). When GitHub refuses the renewal, link again. No scope is asked: what the
link can do comes from the app's permissions, its installations and your own rights. A link
made by an earlier version (an OAuth app) must be made again; revoke that app on GitHub.

`unlink` does not revoke anything on GitHub. To do it: **Settings** > **Applications** >
**Authorized GitHub Apps** > **Revoke**.

## Deploying

The desktop application links the account and creates or deploys a project too, with the same
steps and refusals ([desktop](desktop.md#setting-up-from-the-window)).

```bash
spillway project create my-app --env dev-server-1            # private; --public, --owner <org>
spillway project deploy acme/demo --env dev-server-1
spillway project ls
```

`create` first checks, without changing anything: `git`, `ssh` and `spillway-project` at the version of
the client, a published release to pin, your Git access to GitHub and your name and e-mail address in Git, the app installed on the owner
with a free name, and an environment that answers with room for one more workspace. The repository is
created only if all of it holds.

`create` needs the app's `Repository creation` permission. When GitHub refuses the creation, create
the repository on GitHub, give the app access to it, then `deploy` it. When the app has no
access to a repository just created, `create` says where to give it; run it again after.

`deploy` needs your account to administer the repository, and the app to have access to it (a
public repository can be read without). It goes through these steps:

1. **adopt**, unless the default branch has `.spillway/lock.toml`: a temporary clone with your
   own Git access (SSH to github.com), `spillway-project init` at this client's version
   (`--spillway-version` for another), a commit and a push. `spillway-project` must be on the `PATH`
   at the version of the client, in a folder other accounts cannot write. Hooks are disabled for these calls.
2. **key**: the environment makes the deploy key; you add it, with write access, on the page
   shown. Press Enter, or run the command again later.
3. **clone** on the environment.
4. **workspace**: the first one, on branch `first-workspace` (`--branch`). While the definition leaves
   a field of `workspace` to be decided, such as `up`, the deployment ends without it and names the field.
   Decide it, merge it, and run the command again.

Running the command again resumes: the repository, the adoption and the key are not made
twice; the clone is fetched and the project's `up` command runs again. A deployment that
stopped shows as incomplete in `project ls`. If the project declares commands, the environment asks you to
approve them first, on that environment:
`spillway-env project approve <project> --actor operator` shows them with their fingerprint, and
the same command with `--fingerprint <fingerprint>` approves them, with the content of the scripts
they run ([what an approval covers](spillway-env.md#approval-of-project-commands)). On a remote
environment, the operator account approves a copy that the agents' account hands over
(`project review`, then `project approve --from`): the same section gives the commands.

On another environment, the same `deploy` command skips the adoption.

## Agent mode

```bash
spillway project mode acme/demo                              # standard, sandbox or container
spillway project mode acme/demo container --image registry.example.com/agent:1@sha256:<digest>
spillway project mode acme/demo sandbox
spillway project mode acme/demo standard
```

The mode is `agents.isolation` in `.spillway/project.toml`
([what each mode does](../../specs/spec-hostile-agent.md)). The command never changes the default
branch: it opens a pull request, and the mode changes once that is merged. The branch is made in
a temporary clone and pushed with your own Git access. `--image` is the default image of the
agents, always pinned by digest; it can be left out when the definition has one, and stays there
when going back to `standard`. Only one such pull request can be open at a time.

In the `standard` mode, no agent runs until the operator trusts the repository on the environment
([when isolation is required](spillway-env.md#agents)).

In `sandbox` mode, agents run the programs of the environment, confined
([what the operator prepares](spillway-env.md#agents-in-a-sandbox)); no image is needed.

In `sandbox` and `container` modes, the environment does not run the project's `workspace.up` and `down`
commands. The command needs a version of `spillway-env` that provides this mode on every
environment of the project.

The desktop application does the same from the page of a project (**Mode des agents**, **Changer**),
with the linked GitHub account and your own Git access.

## Agents of a project

From the page of a project, the desktop application also changes its agents, one pull request at a
time for each of these:

- **Choisir les agents actifs** turns agents on and off. The choice is `agents.<key>.enabled` in
  `.spillway/project.toml`, written only where it differs from
  [what Spillway deduces](spillway-project.md). The application says first what is lost: a reviewer
  turned off no longer reads the pull requests, a rule that targets the agent no longer starts, and
  a task given to it fails. The required checks on GitHub do not change.
- **Personnaliser** writes the instructions of the project for one agent, in
  `.spillway/overlays/<key>.md`, beside the text of Spillway, which is shown and never changed.
  **Revenir au texte d'origine** deletes that file.

Nothing changes before the merge, and Spillway never merges. The instructions are at most 32 KiB; a
text that looks like it holds a secret, or that holds invisible characters, is refused. Anyone who can
read the repository can read them. An overlay kept at another path is shown, and changed by hand.

Your provider's command decides what the agent reads: Spillway gives it the name of the agent and the task,
not these files.

## Deploy keys

```bash
spillway project key acme/demo --env dev-server-1            # active, revoked or absent
spillway project key acme/demo --env dev-server-1 --rotate   # new key, to add by hand
```

After a rotation, delete the old key on GitHub (its fingerprint is printed).
