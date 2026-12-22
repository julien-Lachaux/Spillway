# Creating and deploying a project

`spillway github` and `spillway project` run on the workstation. The GitHub token stays there,
in the system keychain (`secret-tool` on Linux, the login keychain on macOS; other systems are
not supported yet). An environment only receives a deploy key of one repository, which you add
on GitHub by hand.

## Linking GitHub

Register an OAuth app on GitHub with the device flow enabled, then:

```bash
spillway github link --client-id <id>   # or SPILLWAY_GITHUB_CLIENT_ID
spillway github status
spillway github repos                   # and whether each has .spillway/
spillway github unlink                  # erases the token; deploy keys stay
```

The scopes asked are `repo` and `read:org`.

## Deploying

```bash
spillway project create my-app --env dev-server-1            # private; --public, --owner <org>
spillway project deploy acme/demo --env dev-server-1
spillway project ls
```

`deploy` needs your account to administer the repository. It goes through these steps:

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
`spillway-env project approve <project> --actor operator`.

On another environment, the same `deploy` command skips the adoption.

## Deploy keys

```bash
spillway project key acme/demo --env dev-server-1            # active, revoked or absent
spillway project key acme/demo --env dev-server-1 --rotate   # new key, to add by hand
```

After a rotation, delete the old key on GitHub (its fingerprint is printed).
