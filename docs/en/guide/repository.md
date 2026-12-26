# Set up a repository

[Français](../../fr/guide/repository.md)

Two settings per project, on GitHub.

## Give the app access

There is nothing to do if [your app](github.md#install-the-app-on-your-repositories) is installed on
all your repositories. Otherwise, add the repository in **Settings > Applications > Installed GitHub
Apps > Configure > Repository access**.

Your account must also administer the repository: GitHub asks for it to add a deploy key.

## Add the deploy key

Each environment has its own key for each repository. It opens that repository only, and your GitHub
token never leaves this computer.

1. When you deploy, the application shows the key, its fingerprint and the GitHub page.
2. On that page, paste the title and the key, and select **Allow write access**.
3. Come back and choose **J'ai ajouté la clé : vérifier**.

GitHub cannot change the access of a key afterwards. If you forgot **Allow write access**, delete the
key and add it again.

## Check or replace a key

On the page of a project, **Tester** asks the environment whether GitHub accepts its key.

To replace a key, use the command shown there, then add the new one on GitHub and delete the old one:

```bash
spillway project key acme/demo --env dev-server-1 --rotate
```
