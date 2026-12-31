# Dépannage

[English](../../en/guide/troubleshooting.md)

Les échecs les plus courants, et quoi faire. Dans l'application, **Que faire ?** après une erreur ouvre la
bonne partie de cette page. Pour chercher vous-même, prenez les mots qui suivent **Détail technique**, ou le
code qu'une commande affiche entre parenthèses à la fin de son message.

## GitHub

| Message | Quoi faire |
| --- | --- |
| `select 'Enable Device Flow' in the settings of the app`, `device_flow_disabled` | Sur la page **General** de votre app, cochez **Enable Device Flow**, enregistrez, puis liez de nouveau. |
| `this app gives tokens that never expire` | Dans les réglages de l'app, activez l'expiration des jetons utilisateur, puis liez de nouveau. |
| `this is not a client id`, `unknown_client_id` | Copiez le **Client ID** de la page **General**, pas l'App ID. |
| `GitHub no longer accepts the link`, `GitHub no longer renews the link` | Liez de nouveau votre compte. |
| `the system keychain is missing`, `keychain_missing` | Sous Linux, installez `secret-tool` et [un trousseau](start.md#le-trousseau-sous-linux), puis rouvrez votre session. |
| `the system keychain refused to keep the token`, `the system keychain is locked`, `the system keychain cannot be reached`, `keychain_unavailable` | Déverrouillez le trousseau de votre session, puis réessayez. Une session ouverte sans la connexion graphique [le laisse verrouillé](start.md#le-trousseau-sous-linux). |
| `GitHub refuses the creation`, `app_cannot_create` | Il manque **Repository creation** à l'app, ou vous ne l'avez pas acceptée sur l'installation. Sinon, créez le dépôt sur GitHub et déployez-le. |
| `the name may already be taken`, `repository_exists` | Choisissez un autre nom, ou liez le dépôt existant. |
| `does not exist, is not visible to you, or the app has no access to it`, `app_not_installed`, `repository_hidden`, `no_access` | [Donnez accès à l'app](repository.md#donner-accès-à-lapp) sur ce dépôt. |
| `your account has no administration right`, `repository_not_administered` | Adressez-vous à un administrateur du dépôt : une clé de déploiement demande ce droit. |

## Déployer un projet

| Message | Quoi faire |
| --- | --- |
| `cannot clone with your Git access` | L'adoption utilise votre propre accès SSH à github.com : vérifiez `ssh -T git@github.com`. |
| `binary_checksum_mismatch` | Le `spillway-project` gardé sur ce poste, dans le dossier que nomme le message, n'est pas celui de la version publiée : il n'a pas été lancé. S'il vient d'un essai ou d'une version compilée par vous, supprimez ce fichier, puis réessayez : il est téléchargé à nouveau. Sinon, ne le lancez pas et signalez-le. |
| `path_conflict` | Le dépôt a autre chose là où [Spillway met ses fichiers](../spillway-project.md). Déplacez ce que nomme le message, poussez, puis réessayez. |
| `submodule_present` | Le dépôt a encore l'ancien sous-module Spillway. Retirez-le comme le dit le message, poussez, puis réessayez. |
| `io_error` | Un fichier de ce poste ne peut pas être lu ou écrit : vérifiez les droits de votre compte et la place libre. |
| `spillway-project init failed` | Lisez la fin du message. La release à épingler doit être publiée, et `spillway-project` dans le `PATH`. |
| `git_key_refused` | GitHub ne connaît pas [la clé SSH de ce poste](github.md#la-clé-ssh-de-ce-poste) : ajoutez-la à votre compte. |
| `Git has no name or no e-mail address`, `git_identity_missing` | Le nom : réglez `SPILLWAY_OPERATOR` dans `environment.conf` de l'environnement local, ou `git config --global user.name`. L'adresse : enregistrez-la sur la page de l'environnement local, ou lancez [`spillway-env identity setup`](../spillway-env.md#identité-git), qui retire `user.name` de Git : réglez celui-ci après. |
| `release_missing`, `release_unreachable`, `release_signature`, `release_no_program` | La release à épingler n'est pas publiée, est injoignable, ne peut pas être vérifiée, ou n'a rien pour ce système : vérifiez la connexion, ou mettez Spillway à jour. Signalez une signature qui ne correspond pas. |
| `the default branch is protected`, `branch_protected` | Le message donne le dossier du commit : poussez-le sur une branche, fusionnez sa pull request, puis réessayez. |
| `the deploy key cannot write`, `key_read_only` | Supprimez la clé sur GitHub et ajoutez-la de nouveau avec **Allow write access**. |
| `the first workspace does not start` | Le reste est fait. Corrigez la cause ci-dessous, puis réessayez cette étape. |

## Un environnement

| Message | Quoi faire |
| --- | --- |
| `unreachable` | Vérifiez que la machine est allumée, que le réseau privé fonctionne, et `ssh -o BatchMode=yes <adresse> true`. |
| `ssh_key_refused` | La machine répond mais refuse votre clé : vérifiez l'utilisateur, et que votre clé publique y est autorisée. |
| `spillway_env_missing`, `legacy_spillway_env` | [Installez Spillway](../install.md) sur la machine. Celle qui a l'ancien outil est d'abord migrée. |
| `not_installed` | Ce poste n'a pas `spillway-env` : il n'accueille ni projet ni atelier. Rien n'est en panne. Un environnement est un système Linux : sous Windows, [ajoutez-en un distant](environments.md) ; sous Linux, [préparez ce poste](../spillway-env.md#environnement-local) si vous voulez y travailler. |
| `incompatible` (`incompatible_contract`) | Le message dit quel côté est trop ancien : [mettez-le à jour](../install.md#mise-à-jour). |
| `fingerprint_changed`, `host_key_changed` | La clé de la machine a changé depuis votre confirmation. Si vous ne l'avez pas réinstallée, arrêtez-vous et cherchez pourquoi. |
| `not_configured` | Il manque un réglage sur la machine : lancez-y `spillway-env environment check`. |
| `limit_above_ceiling` | Root fixe le plafond sur la machine (`SPILLWAY_MAX_WORKSPACES_CEILING`). |

Une machine réinstallée a une nouvelle clé d'hôte : retirez l'environnement, puis ajoutez-le de nouveau.

## Un atelier

| Code | Quoi faire |
| --- | --- |
| `command_not_approved` | [Approuvez les commandes](workspaces.md#commandes-à-approuver) sur cet environnement. |
| `limit_reached` | Supprimez un atelier, arrêtés et en échec compris, ou relevez la limite. |
| `hook_failed` | La commande du projet a échoué : lisez **Journaux**. |
| `workspace_not_ready` | L'application n'a pas répondu à temps : lisez **Journaux**. |
| `posture_violation` | Un conteneur prend plus que permis. Le message le nomme : voir [ce qui est refusé](../spillway-env.md#ce-que-les-conteneurs-dun-workspace-ne-peuvent-pas-prendre). |
| `worktree_dirty` | Il reste du travail non commité : commitez-le dans l'atelier, puis supprimez de nouveau. |
| `not_all_merged` | L'atelier a un commit que la pull request fusionnée n'a pas : envoyez-le, ou supprimez l'atelier seul si vous n'en avez pas besoin. |
| `not_merged` | La dernière pull request de la branche n'est pas fusionnée : fusionnez-la, ou supprimez l'atelier seul. |
| `worktree_in_use` | La branche est déjà extraite ailleurs : utilisez cet atelier, ou une autre branche. |
| `busy` | Un agent ou une autre commande y est à l'œuvre : attendez, ou arrêtez l'agent. |
| `project_requires_newer` | Le projet épingle un Spillway plus récent : [mettez à jour `spillway-env`](../install.md#mise-à-jour) sur cette machine. |

## Où chercher

- **Vérifier la connexion**, sur la fiche d'un environnement, refait ses vérifications.
- Sur l'environnement, `spillway-env environment check` dit ce qui ne va pas et
  `spillway-env workspace logs <slug>` donne les journaux.
- **Journal** liste ce que les agents ont fait.
<!-- translates: 16a0c1d38ac2df738443c8c8a9da8ac49affdb0a -->
