# Creating and deploying a project

`spillway github` and `spillway project` run on the workstation. The GitHub tokens stay there,
in the system keychain (`secret-tool` on Linux, the login keychain on macOS, Credential Manager
on Windows; other systems are not supported). An environment only receives a deploy key of one repository, which you add
on GitHub by hand.

## Registering the GitHub App (once)

Spillway links through a [GitHub App](https://docs.github.com/en/apps). The client id of Spillway's
own app is built into the binary. That app can only be installed on the account that owns it:
to use Spillway with another account, register yours as below. It needs no private key, no client
secret and no webhook.

1. On GitHub: your picture > **Settings** > **Developer settings** > **GitHub Apps** >
   **New GitHub App**.
2. **GitHub App name**: any free name. **Homepage URL**: any, such as your profile.
3. **Callback URL**: empty.
4. Keep **Expire user authorization tokens** selected (Spillway refuses tokens that never
   expire).
5. Select **Enable Device Flow**.
6. Under **Webhook**, clear **Active**.
7. **Repository permissions**, and nothing else:

   | Permission | Access | Used for |
   |---|---|---|
   | Metadata | Read-only (set by GitHub) | listing and reading repositories |
   | Contents | Read-only | whether a repository has `.spillway/` |
   | Repository creation | Read and write | creating a repository (`project create`) |
   | Pull requests | Read and write | opening the pull request of a reviewed task, reading its state |

8. **Where can this GitHub App be installed?**: **Only on this account**, or **Any account** if
   you also create or deploy in organisations.
9. **Create GitHub App**, and note its **Client ID** (not the App ID). It is not a secret.
10. **Install App** (left menu): install it on your account and each organisation, on all
    repositories or the chosen ones. Repositories it has no access to are not listed.

Leave `Administration` on **No access**: it would also allow deleting those repositories, for
Spillway and for whoever reads the keychain of this account. The only writes Spillway sends are a
repository creation and the opening of a pull request. Without `Repository creation`, everything
works except `project create`.

Deploy keys are added by hand: adding one through the API would need `Administration: write`.

After changing the permissions of the app, accept them on each installation: **Settings** >
**Applications** > **Installed GitHub Apps** > **Configure**.

## Linking

`link` needs no option with Spillway's own app. For another one, give its client id with
`--client-id`, else with `SPILLWAY_GITHUB_CLIENT_ID`; both override the built-in id. To build yours
into the binary instead, change `APP_CLIENT_ID` in `crates/spillway/src/deploy.rs`.

```bash
spillway github link                    # --client-id <id> or SPILLWAY_GITHUB_CLIENT_ID for another app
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

`create` needs the app's `Repository creation` permission. When GitHub refuses the creation, create
the repository on GitHub, give the app access to it, then `deploy` it. When the app has no
access to a repository just created, `create` says where to give it; run it again after.

`deploy` needs your account to administer the repository, and the app to have access to it (a
public repository can be read without). It goes through these steps:

1. **adopt**, unless the default branch has `.spillway/lock.toml`: a temporary clone with your
   own Git access (SSH to github.com), `spillway-project init` at this client's version
   (`--spillway-version` for another), a commit and a push. Hooks are disabled for these calls.
2. **key**: the environment makes the deploy key; you add it, with write access, on the page
   shown. Press Enter, or run the command again later.
3. **clone** on the environment.
4. **workspace**: the first one, on branch `first-workspace` (`--branch`).

Running the command again resumes: the repository, the adoption and the key are not made
twice; the clone is fetched and the project's `up` command runs again. A deployment that
stopped shows as incomplete in `project ls`. If the project declares commands, the environment asks you to
approve them first, on that environment:
`spillway-env project approve <project> --actor operator` shows them with their fingerprint, and
the same command with `--fingerprint <fingerprint>` approves them.

On another environment, the same `deploy` command skips the adoption.

## Deploy keys

```bash
spillway project key acme/demo --env dev-server-1            # active, revoked or absent
spillway project key acme/demo --env dev-server-1 --rotate   # new key, to add by hand
```

After a rotation, delete the old key on GitHub (its fingerprint is printed).
