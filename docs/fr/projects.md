# Créer et déployer un projet

[English](../en/projects.md)

`spillway github` et `spillway project` tournent sur le poste. Les jetons GitHub y restent, dans le
trousseau du système ([`secret-tool` et un trousseau](guide/start.md#le-trousseau-sous-linux) sous Linux, le trousseau de session sous macOS, le Gestionnaire
d'identification sous Windows ; les autres systèmes ne sont pas pris en charge). Un environnement ne
reçoit qu'une clé de déploiement d'un seul dépôt, que vous ajoutez sur GitHub à la main.

## Votre GitHub App (une fois)

Spillway se lie par une [GitHub App](https://docs.github.com/en/apps) que vous créez. Spillway n'en
fournit aucune, et aucune n'est partagée : le propriétaire d'une app peut agir sur les dépôts où elle est
installée, la vôtre doit donc vous appartenir. Elle n'a besoin ni de clé privée, ni de client secret, ni
de webhook.

1. Lancez `spillway github app` et ouvrez l'adresse affichée, ou utilisez **Configurer GitHub** dans
   l'application : le formulaire est rempli, permissions comprises. À la main : votre photo >
   **Settings** > **Developer settings** > **GitHub Apps** > **New GitHub App**.
2. **GitHub App name** : un nom libre, de 34 caractères au plus.
3. Cochez **Enable Device Flow** (l'adresse ne peut pas le faire).
4. Laissez **Expire user authorization tokens** coché (Spillway refuse les jetons qui n'expirent jamais).
5. Vérifiez le reste : **Homepage URL** est libre, **Callback URL** reste vide, **Webhook > Active** est
   décoché.
6. **Repository permissions**, et rien d'autre :

   | Permission | Accès | Sert à |
   |---|---|---|
   | Metadata | Lecture (imposée par GitHub) | lister et lire les dépôts |
   | Contents | Lecture | savoir si un dépôt a `.spillway/`, et lire sa définition |
   | Repository creation | Lecture et écriture | créer un dépôt (`project create`) |
   | Pull requests | Lecture et écriture | ouvrir la pull request d'une tâche relue ou d'un changement de la définition, lire son état |

7. **Where can this GitHub App be installed?** : **Only on this account**. Pour créer ou déployer dans une
   organisation, créez l'app là-bas, dans les réglages de l'organisation.
8. **Create GitHub App**, et copiez son **Client ID** (pas l'App ID). Ce n'est pas un secret.
9. **Install App** (menu de gauche) : installez-la sur tous les dépôts ou sur ceux de votre choix. Les
   dépôts auxquels elle n'a pas accès ne sont pas listés.
10. Enregistrez le client id sur ce poste :

    ```bash
    spillway github app --client-id <client id>
    ```

Il est gardé dans `github.toml`, à côté de `environments.toml`. `SPILLWAY_GITHUB_CLIENT_ID` l'emporte sur
lui, et le `--client-id` de `link` sur les deux.

Laissez `Administration` sur **No access** : elle permettrait aussi de supprimer ces dépôts, à quiconque
lit le trousseau de ce compte. Les seules écritures qu'envoie Spillway sont la création d'un dépôt et
l'ouverture d'une pull request. Sans `Repository creation`, tout fonctionne sauf `project create`.

Les clés de déploiement s'ajoutent à la main : les ajouter par l'API demanderait `Administration: write`.

Après un changement des permissions de l'app, acceptez-les sur chaque installation : **Settings** >
**Applications** > **Installed GitHub Apps** > **Configure**.

## Lier

```bash
spillway github link
spillway github status
spillway github repos                   # those of the installations, and whether each has .spillway/
spillway github unlink                  # erases the tokens here; deploy keys stay
```

Le jeton d'accès dure 8 heures et se renouvelle seul avec le jeton de renouvellement (environ 6 mois,
remplacé à chaque usage). Quand GitHub refuse le renouvellement, liez de nouveau. Aucun scope n'est
demandé : ce que peut faire le lien vient des permissions de l'app, de ses installations et de vos propres
droits. Un lien fait par une version antérieure (une app OAuth) doit être refait ; révoquez cette app sur
GitHub.

`unlink` ne révoque rien sur GitHub. Pour le faire : **Settings** > **Applications** > **Authorized GitHub
Apps** > **Revoke**.

## Déployer

L'application de bureau lie aussi le compte et crée ou déploie un projet, avec les mêmes étapes et les
mêmes refus ([application](desktop.md#mettre-en-place-depuis-la-fenêtre)).

```bash
spillway project create my-app --env dev-server-1            # private; --public, --owner <org>
spillway project deploy acme/demo --env dev-server-1
spillway project ls
```

`create` vérifie d'abord, sans rien changer : `git`, `ssh` et `spillway-project` à la version du client, une
release publiée à épingler, votre accès Git à GitHub, votre nom et votre adresse e-mail dans Git, l'app installée chez le propriétaire avec un nom libre, et
un environnement qui répond et a la place d'un workspace de plus. Le dépôt n'est créé que si tout est réuni.

`create` a besoin de la permission `Repository creation` de l'app. Quand GitHub refuse la création, créez
le dépôt sur GitHub, donnez-y accès à l'app, puis faites `deploy`. Quand l'app n'a pas accès à un dépôt
tout juste créé, `create` dit où le lui donner ; relancez la commande ensuite.

`deploy` demande que votre compte administre le dépôt, et que l'app y ait accès (un dépôt public se lit
sans). Il passe par ces étapes :

1. **adopt**, sauf si la branche par défaut a `.spillway/lock.toml` : un clone temporaire avec votre propre
   accès Git (SSH vers github.com), `spillway-project init` à la version de ce client
   (`--spillway-version` pour une autre), un commit et un push. `spillway-project` doit être dans le
   `PATH` à la version du client, dans un dossier où les autres comptes ne peuvent pas écrire. Les hooks sont désactivés pour ces appels.
2. **key** : l'environnement fabrique la clé de déploiement ; vous l'ajoutez, avec le droit d'écriture, sur
   la page affichée. Appuyez sur Entrée, ou relancez la commande plus tard.
3. **clone** sur l'environnement.
4. **workspace** : le premier, sur la branche `first-workspace` (`--branch`). Tant que la définition laisse
   un champ de `workspace` à décider, comme `up`, le déploiement se termine sans lui et nomme le champ.
   Décidez-le, fusionnez-le, puis relancez la commande.

Relancer la commande reprend le déploiement : le dépôt, l'adoption et la clé ne sont pas refaits ; le clone
est mis à jour et la commande `up` du projet est relancée. Un déploiement interrompu apparaît incomplet
dans `project ls`. Si le projet déclare des commandes, l'environnement vous demande de les approuver
d'abord, sur cet environnement :
`spillway-env project approve <project> --actor operator` les affiche avec leur empreinte, et la même
commande avec `--fingerprint <fingerprint>` les approuve, avec le contenu des scripts qu'elles lancent
([ce que couvre une approbation](spillway-env.md#approbation-des-commandes-du-projet)). Sur un environnement
distant, le compte opérateur approuve une copie que remet le compte des agents (`project review`, puis
`project approve --from`) : la même section donne les commandes.

Sur un autre environnement, la même commande `deploy` saute l'adoption.

## Mode des agents

```bash
spillway project mode acme/demo                              # standard, sandbox or container
spillway project mode acme/demo container --image registry.example.com/agent:1@sha256:<digest>
spillway project mode acme/demo sandbox
spillway project mode acme/demo standard
```

Le mode est `agents.isolation` dans `.spillway/project.toml`
([ce que fait chaque mode](../../specs/spec-hostile-agent.md)). La commande ne change jamais la branche par
défaut : elle ouvre une pull request, et le mode change une fois celle-ci fusionnée. La branche est faite
dans un clone temporaire et poussée avec votre propre accès Git. `--image` est l'image par défaut des
agents, toujours épinglée par empreinte ; elle peut être omise quand la définition en a une, et y reste
quand on revient à `standard`. Une seule pull request de ce type peut être ouverte à la fois.

En mode `standard`, aucun agent ne tourne tant que l'opérateur n'a pas déclaré le dépôt fiable sur l'environnement
([quand l'isolation est exigée](spillway-env.md#agents)).

En mode `sandbox`, les agents utilisent les programmes de l'environnement, confinés
([ce que l'opérateur prépare](spillway-env.md#agents-dans-un-sandbox)) ; aucune image n'est nécessaire.

Dans les modes `sandbox` et `container`, l'environnement ne lance pas les commandes `workspace.up` et `down` du projet. La
commande demande une version de `spillway-env` qui fournit ce mode sur chaque environnement du projet.

L'application de bureau fait de même depuis la page d'un projet (**Mode des agents**, **Changer**), avec le
compte GitHub lié et votre propre accès Git.

## Agents d'un projet

Depuis la page d'un projet, l'application de bureau change aussi ses agents, par une seule pull request à la
fois pour chacun de ces gestes :

- **Choisir les agents actifs** active et désactive des agents. Le choix est `agents.<key>.enabled` dans
  `.spillway/project.toml`, écrit seulement là où il diffère de
  [ce que Spillway déduit](spillway-project.md). L'application dit d'abord ce qui est perdu : un relecteur
  désactivé ne lit plus les pull requests, une règle qui vise l'agent ne démarre plus, et une tâche qui lui
  est confiée échoue. Les vérifications exigées sur GitHub ne changent pas.
- **Personnaliser** écrit les consignes du projet pour un agent, dans `.spillway/overlays/<key>.md`, à côté
  du texte de Spillway, qui est montré et jamais modifié. **Revenir au texte d'origine** supprime ce fichier.

Rien ne change avant la fusion, et Spillway ne fusionne jamais. Les consignes font au plus 32 Kio ; un texte
qui semble contenir un secret, ou qui contient des caractères invisibles, est refusé. Quiconque lit le dépôt
peut les lire. Une surcouche gardée à un autre chemin est montrée, et se change à la main.

La commande de votre fournisseur décide de ce que l'agent lit : Spillway lui donne le nom de l'agent et la
tâche, pas ces fichiers.

## Clés de déploiement

```bash
spillway project key acme/demo --env dev-server-1            # active, revoked or absent
spillway project key acme/demo --env dev-server-1 --rotate   # new key, to add by hand
```

Après une rotation, supprimez l'ancienne clé sur GitHub (son empreinte est affichée).
<!-- translates: ac2b0ae510cc3dca80a1316d6c37f3c87d1985a5 -->
