# Troubleshooting

[Français](../../fr/guide/troubleshooting.md)

The most common failures, and what to do. In the application, **Que faire ?** after an error opens the right
part of this page. To search it yourself, look for the words after **Détail technique**, or for the code
that a command shows in brackets at the end of its message.

## GitHub

| Message | What to do |
| --- | --- |
| `select 'Enable Device Flow' in the settings of the app`, `device_flow_disabled` | On your app's **General** page, select **Enable Device Flow**, save, then link again. |
| `this app gives tokens that never expire` | In the app's settings, turn on the expiry of user tokens, then link again. |
| `this is not a client id`, `unknown_client_id` | Copy the **Client ID** of the **General** page, not the App ID. |
| `GitHub no longer accepts the link`, `GitHub no longer renews the link` | Link your account again. |
| `the system keychain is missing`, `keychain_missing` | On Linux, install `secret-tool` and [a keychain](start.md#the-keychain-on-linux), then open your session again. |
| `the system keychain refused to keep the token`, `the system keychain is locked`, `the system keychain cannot be reached`, `keychain_unavailable` | Unlock the keychain of your session, then try again. A session opened without the graphical login [leaves it locked](start.md#the-keychain-on-linux). |
| `GitHub refuses the creation`, `app_cannot_create` | The app lacks **Repository creation**, or you have not accepted it on the installation. Otherwise, create the repository on GitHub and deploy it. |
| `the name may already be taken`, `repository_exists` | Choose another name, or link the existing repository. |
| `does not exist, is not visible to you, or the app has no access to it`, `app_not_installed`, `repository_hidden`, `no_access` | [Give the app access](repository.md#give-the-app-access) to the repository. |
| `your account has no administration right`, `repository_not_administered` | Ask an administrator of the repository: a deploy key needs this right. |

## Deploying a project

| Message | What to do |
| --- | --- |
| `cannot clone with your Git access` | The adoption uses your own SSH access to github.com: check `ssh -T git@github.com`. |
| `binary_checksum_mismatch` | The `spillway-project` kept on this computer, in the folder that the message names, is not the one of the published release, so it was not run. If it comes from a trial or from a build of your own, delete that file and retry: it is downloaded again. Otherwise, do not run it and report it. |
| `path_conflict` | The repository has something else where [Spillway puts its files](../spillway-project.md). Move what the message names, push, then retry. |
| `submodule_present` | The repository still has the former Spillway submodule. Remove it as the message says, push, then retry. |
| `io_error` | A file of this computer cannot be read or written: check the rights of your account and the free space. |
| `spillway-project init failed` | Read the end of the message. The release to pin must be published, and `spillway-project` on the `PATH`. |
| `git_key_refused` | GitHub does not know [the SSH key of this computer](github.md#the-ssh-key-of-this-computer): add it to your account. |
| `Git has no name or no e-mail address`, `git_identity_missing` | The name: set `SPILLWAY_OPERATOR` in `environment.conf` of the local environment, or `git config --global user.name`. The address: save it on the page of the local environment, or run [`spillway-env identity setup`](../spillway-env.md#git-identity), which removes `user.name` from Git: set that one after. |
| `release_missing`, `release_unreachable`, `release_signature`, `release_no_program` | The release to pin is not published, cannot be reached, cannot be verified, or has nothing for this system: check the connection, or update Spillway. Report a signature that does not match. |
| `the default branch is protected`, `branch_protected` | The message gives the folder of the commit: push it to a branch, merge its pull request, then retry. |
| `the deploy key cannot write`, `key_read_only` | Delete the key on GitHub and add it again with **Allow write access**. |
| `the first workspace does not start` | The rest is done. Fix the cause below, then retry this step. |

## An environment

| Message | What to do |
| --- | --- |
| `unreachable` | Check that the machine is on, that the private network is up, and `ssh -o BatchMode=yes <address> true`. |
| `ssh_key_refused` | The machine answers but refuses your key: check the user, and that your public key is authorised for it. |
| `spillway_env_missing`, `legacy_spillway_env` | [Install Spillway](../install.md) on the machine. One that has the former tool is migrated first. |
| `not_installed` | This computer has no `spillway-env`, so it holds no project and no workspace. Nothing is wrong. An environment is a Linux system: on Windows, [add a remote one](environments.md); on Linux, [set this computer up](../spillway-env.md#local-environment) if you want to work on it. |
| `incompatible` (`incompatible_contract`) | The message says which side is too old: [update it](../install.md#update). |
| `fingerprint_changed`, `host_key_changed` | The key of the machine changed since you confirmed it. If you did not reinstall it, stop and find out why. |
| `not_configured` | A setting is missing on the machine: run `spillway-env environment check` there. |
| `limit_above_ceiling` | Root sets the ceiling on the machine (`SPILLWAY_MAX_WORKSPACES_CEILING`). |

A reinstalled machine has a new host key: remove the environment, then add it again.

## A workspace

| Code | What to do |
| --- | --- |
| `command_not_approved` | [Approve the commands](workspaces.md#commands-to-approve) on that environment. |
| `limit_reached` | Delete a workspace, stopped and failed ones included, or raise the limit. |
| `hook_failed` | The project's command failed: read **Journaux**. |
| `workspace_not_ready` | The app did not answer in time: read **Journaux**. |
| `posture_violation` | A container takes more than it may. The message names it: see [what is refused](../spillway-env.md#what-a-workspaces-containers-may-not-take). |
| `worktree_dirty` | There is uncommitted work: commit it in the workspace, then delete again. |
| `not_all_merged` | The workspace has a commit that the merged pull request does not have: send it, or delete the workspace alone if you do not need it. |
| `not_merged` | The last pull request of the branch is not merged: merge it, or delete the workspace alone. |
| `worktree_in_use` | The branch is already checked out elsewhere: use that workspace, or another branch. |
| `busy` | An agent or another command is at work there: wait, or stop the agent. |
| `project_requires_newer` | The project pins a newer Spillway: [update `spillway-env`](../install.md#update) there. |

## Where to look

- **Vérifier la connexion**, on the page of an environment, runs its checks again.
- On the environment, `spillway-env environment check` says what is wrong and
  `spillway-env workspace logs <slug>` gives the logs.
- **Journal** lists what the agents did.
