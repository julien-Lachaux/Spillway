# Set up GitHub

[Français](../../fr/guide/github.md)

Done once per computer.

## Create your app

Spillway goes through a GitHub App that you create. None ships with Spillway: yours belongs to you
alone, and nobody else can reach your repositories through it.

1. In **Configuration > GitHub**, choose **Ouvrir le formulaire GitHub**. The form opens in your
   browser, already filled in.
2. Give the app a name that is free on GitHub, 34 characters at most.
3. Select **Enable Device Flow**, which the link cannot do for you.
4. Keep **Expire user authorization tokens** selected: Spillway refuses tokens that never expire.
5. Choose **Create GitHub App**.

To create or deploy projects in an organisation, create the app in the settings of that organisation.

## Install the app on your repositories

An app only sees the repositories it is installed on. On its page, open **Install App** and choose
all repositories, or only some: in that case, each new project asks you to
[add its repository](repository.md#give-the-app-access).

## Save the Client ID

Copy the **Client ID** from the app's **General** page into the application. It is neither the App ID
nor a secret. It is saved on this computer.

## Link your account

Choose **Lier un compte GitHub**, then **Lier un compte**. The application shows a code and the page
where you enter it. The tokens stay in this computer's keychain and are never displayed.

**Délier le compte GitHub** erases them from this computer. To also withdraw the access on GitHub:
**Settings > Applications > Authorized GitHub Apps > Revoke**.

## Permissions requested

| Permission | Access | Used for |
| --- | --- | --- |
| Metadata | Read-only | listing and reading repositories |
| Contents | Read-only | knowing whether `.spillway/` exists |
| Repository creation | Read and write | creating a repository |
| Pull requests | Read and write | opening a pull request, reading its state |

Leave **Administration** on **No access**: it would also allow deleting your repositories.

After changing the permissions of the app, accept them in **Settings > Applications > Installed
GitHub Apps > Configure**.

The same steps on the command line are in
[creating and deploying a project](../projects.md#your-github-app-once).
