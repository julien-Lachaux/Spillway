# Set up a repository

[Français](../../fr/guide/repository.md)

Four settings per project, on GitHub.

## Give the app access

There is nothing to do if [your app](github.md#install-the-app-on-your-repositories) is installed on
all your repositories. Otherwise, add the repository in **Settings > Applications > Installed GitHub
Apps > Configure > Repository access**.

Your account must also administer the repository: GitHub asks for it to add a deploy key.

## Add the deploy key

Each environment has its own key for each repository. It opens that repository only, and your GitHub
token never leaves this computer.

1. When you deploy, the application shows the key. Choose **Copier la clé et ouvrir GitHub**.
2. On the GitHub page, paste the title and the key, and select **Allow write access**.
3. Come back: the application sees the key once it is added, and the deployment goes on by itself.

GitHub cannot change the access of a key afterwards. If you forgot **Allow write access**, delete the
key and add it again.

## Import the rules

The rules (*rulesets*) that the project expects are compared with those of GitHub, on the page of the project.

1. Spillway saves one file per missing rule. In **Settings > Rules > Rulesets**, choose **New ruleset > Import
   a ruleset**, once per file.
2. Open each rule that is turned off, and set it to **Active**.
3. Correct in the others what the application lists.

GitHub offers no rules on a private repository of a free account: go on without them.

## Choose the default branch

Pull requests go to the default branch. When it is not the one the project expects, open **Settings >
General > Default branch**, choose the two arrows, then the expected branch, and **Update**.

## Check or replace a key

On the page of a project, **Tester** asks the environment whether GitHub accepts its key.

To replace a key, use the command shown there, then add the new one on GitHub and delete the old one:

```bash
spillway project key acme/demo --env dev-server-1 --rotate
```

## Choose the required reviews

**Revues exigées**, on the page of a project, names the two jobs of its CI that must succeed before a
merge: the review of the pull request, and the security review. **Choisir** lists the jobs of
`.github/workflows` and opens a pull request with your choice. Once it is merged, update the ruleset on
GitHub too: it still requires the former names.

A job that cannot be required is listed with the reason. A CI other than GitHub Actions is not read:
[name its two checks by hand](../desktop.md#setting-up-from-the-window).

## Change the mode of the agents

**Mode des agents**, on the page of a project, says how its agents are kept apart:

| Mode | What an agent runs in |
| --- | --- |
| Standard | the account of the environment, shared with the other agents |
| Sandbox | a sandbox of the system, which shows it its workspace only |
| Conteneur | a container of its own, with its workspace only |

A new project is in the Standard mode, and **no agent runs in it until you trust the repository** on the
environment, from this page or [from the one of that environment](environments.md#trust-a-repository). Without that
trust, choose **Sandbox** or **Conteneur**. A level 5 task needs one of the two on a shared machine, even for a
trusted repository. **Changer** opens a pull request, and
the mode changes for the next sessions once you merge it. In these two modes, the start command of the
project does not run, and [the environment must be prepared](../spillway-env.md#agents-in-containers).
