# Set up GitHub

[Français](../../fr/guide/github.md)

Done once per computer, in four steps. **Configurer GitHub**, in the first launch or in
**Configuration > GitHub**, takes you through them over the whole window: it opens the right page of
GitHub, shows where to click and checks each step. Leave at any time: **Reprendre la configuration**
continues at the first step that is not checked.

## Create your app

Spillway goes through a GitHub App that you create. None ships with Spillway: yours belongs to you
alone, and nobody else can reach your repositories through it.

1. Choose **Ouvrir le formulaire**. The form opens in your browser, already filled in.
2. Give the app a name that is free on GitHub, 34 characters at most.
3. Select **Enable Device Flow**, which the link cannot do for you.
4. Keep **Expire user authorization tokens** selected: Spillway refuses tokens that never expire.
5. Choose **Create GitHub App**, then **J'ai créé l'app** in the application.

To create or deploy projects in an organisation, create the app in the settings of that organisation.

## Save the Client ID

Copy the **Client ID** from the app's **General** page into the application, then choose
**Vérifier**: GitHub is asked whether it knows the app and whether its Device Flow is on. The Client
ID is neither the App ID nor a secret. It is saved on this computer.

## Link your account

Choose **Copier le code et ouvrir GitHub**, paste the code there and authorise your app. The tokens
stay in this computer's keychain and are never displayed.

**Vérifier le lien**, in **Configuration > GitHub**, asks GitHub whether the link still works and says
when it was checked. **Non vérifié** means that GitHub could not be asked: the link may be fine.
**Refusé par GitHub** means that it no longer works: unlink the account, then link it again.

**Délier le compte GitHub** erases them from this computer. To also withdraw the access on GitHub:
**Settings > Applications > Authorized GitHub Apps > Revoke**.

## Install the app on your repositories

An app only sees the repositories it is installed on. Choose **Ouvrir vos apps**, then on GitHub
**Edit** beside your app, **Install App** and **Install**. Choose all repositories, or only some: in
that case, each new project asks you to [add its repository](repository.md#give-the-app-access).

The application sees the installation by itself, and says which permission is missing if one is. It
stops looking after 15 minutes: **Vérifier à nouveau** starts again.

## The SSH key of this computer

Git shows this key to GitHub when Spillway sends commits from this computer. The checks before a project is
created look for it, and guide you when something is missing:

1. **Créer la clé** makes it, with a passphrase of your choice. Keep the passphrase in your password
   manager: Spillway does not store it.
2. **Copier la clé et ouvrir GitHub** opens the page where you paste it, as an **Authentication Key** of your
   account.
3. **J'ai ajouté la clé, vérifier** tests it.

An existing key is never replaced. With a passphrase, the application asks for it once, at the first access
to GitHub that needs it (a check, a publication, a pull request that changes the definition), then goes on
with what you asked. It forgets it when it closes. **Without one, any program that runs under your account, agents
included, can push to your repositories.**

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
