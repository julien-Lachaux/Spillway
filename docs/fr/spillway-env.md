# `spillway-env` (Rust) : ligne de commande et RPC

[English](../en/spillway-env.md)

Un binaire par environnement, lancé sous le compte des agents, jamais en root (sauf `setup`, `install` et `self-update`
sur un environnement distant). Il ne pose jamais de question. Les résultats vont sur stdout, les messages sur stderr.

Implémentés aujourd'hui : `version`, `environment info|check|stats|history`,
[`metrics collect|install`](#historique-du-cpu-et-de-la-mémoire), [`journal export`](#journal-des-tentatives),
[`run list|output`](#runs-dun-runner), les commandes [`repo`](#dépôts-et-clés-de-déploiement),
[`group`](#groupes-et-contexte-partagé) et [`identity`](#identité-git), `workspace list|show|up|down|stats|logs`, `worktree list|remove`, `route list|remove`,
[`trust list|add|remove`](#dépôts-fiables), [`project approve`](#approbation-des-commandes-du-projet), et
`environment request-limit|request-update|request-roles|request-runner`
([demandes](#demandes-et-service-de-mise-à-jour)), [`install`](install.md) et `self-update`.
Sur un [environnement local](#environnement-local) : `setup`, et les demandes sont appliquées aussitôt.
Sur un environnement distant, root lance [`setup`](#réglages).
Les autres commandes du contrat répondent `unknown_command`. L'outil Bash de
[scripts/vps-dev-setup/](../../scripts/vps-dev-setup/README.md) reste la référence tant que ce binaire n'est pas livré.
Les appels qui changent quelque chose sont inscrits au [journal des appels](#journal-des-appels).

## Ligne de commande

```bash
spillway-env version
spillway-env environment info [--json] [--actor <actor>]
```

La sortie est du texte simple ; `--json` affiche la ligne de résultat décrite plus bas. `<actor>` est `operator`,
`orchestrator` ou `provider/model@version` ; sans l'option, c'est `$SPILLWAY_MODEL`, sinon `unknown`. Il est déclaré, pas
vérifié : sur un environnement distant, [`project approve`](#approbation-des-commandes-du-projet) et
[`trust add|remove`](#dépôts-fiables) regardent le compte à la place.

## Environnement local

Un poste de travail est un environnement comme un serveur : mêmes commandes, mêmes workspaces et même disposition, le tout
sous le compte de l'opérateur, sans root. Ses réglages sont `~/.config/spillway/environment.conf`, et ses URL sont
`http://<slug>.localhost:<port>` : utilisez l'`url` que rend une commande, n'en construisez jamais une.

Il lui faut Git, `curl`, Podman 5.1 ou plus récent sans root et une session utilisateur systemd (sous WSL, `systemd=true`
dans `/etc/wsl.conf`). Puis :

```bash
spillway-env setup --operator "Jane Doe"     # [--name] [--port] [--image] [--runner]
spillway-env environment check
spillway-env repo prepare https://github.com/acme/demo-site   # then add the key, and repo clone
spillway-env project approve demo-site --actor operator       # if it declares commands: read
spillway-env project approve demo-site --actor operator --fingerprint <shown>    # then approve
spillway-env workspace up demo-site fix/login
```

`setup` peut être relancé ; il garde ce qu'on ne lui demande pas de changer. Il

- écrit les réglages manquants : nom `local`, rôles `sensei,dev`, et le runner donné avec `--runner <name>` (un runner ou
  des rôles déjà fixés sont gardés, avec un avertissement pour un runner) ;
- crée le réseau de bordure et télécharge l'image Traefik si elle est absente ;
- écrit `~/.config/spillway/traefik/traefik.yml` et l'unité utilisateur
  `~/.config/containers/systemd/traefik.container` (`traefik.service`, conteneur `spillway-proxy`, épinglé à l'image
  téléchargée) ;
- la démarre et attend qu'elle réponde sur `127.0.0.1:<port>` ; avec SELinux, son démarrage réétiquette
  `~/.config/spillway/traefik` pour que des conteneurs puissent le lire ;
- installe et démarre le [collecteur de mesures](#historique-du-cpu-et-de-la-mémoire).

Le proxy n'écoute que sur l'adresse de bouclage, en HTTP simple, n'a pas d'API et aucun accès à Podman. Le port est
`SPILLWAY_PROXY_PORT`, 8880 par défaut, puisqu'un proxy sans root ne peut pas prendre le 80 ; lancez `setup --port <port>`
pour le changer, puis `workspace up` sur les workspaces existants pour renouveler leurs URL. Lancez-le sans root ; il
refuse (`not_permitted`) en root, ou quand il trouve un `traefik.service`, une unité (celle du collecteur comprise) ou une
configuration de proxy qu'il n'a pas écrits.

L'unité démarre avec la session de l'utilisateur ; `loginctl enable-linger` la démarre au lancement de la machine. Pour
mettre à jour Traefik, lancez `setup --image docker.io/library/traefik:<version>`. Pour retirer le proxy :

```bash
systemctl --user stop traefik.service
rm ~/.config/containers/systemd/traefik.container
systemctl --user daemon-reload
```

Les navigateurs résolvent `*.localhost` vers la machine elle-même. D'autres programmes non : pour eux,
`curl --resolve <host>:<port>:127.0.0.1 <url>`.

`spillway-env environment request-limit --max-workspaces <n>` (ou `--max-runs <n>`, rôle `runner`) écrit la limite dans le
fichier de réglages, en gardant ses autres lignes. Il refuse moins de workspaces qu'il n'en existe, et plus de runs que
`SPILLWAY_MAX_RUNS_CEILING`. Arguments RPC : `max_workspaces` ou `max_runs`, un seul des deux ; la réponse est
`{"limits":{...}}`, comme dans `environment info`. Sur un environnement distant, c'est une
[demande](#demandes-et-service-de-mise-à-jour).

Les autres demandes sont aussi appliquées aussitôt, avec les mêmes règles de refus que sur un environnement distant ; la
réponse est `{"request":{"kind","value","state":"done"}}`.

- `request-roles <role,...>` écrit `SPILLWAY_ROLES` ; un `sensei` déclaré reste. Ajouter `orchestrator` télécharge d'abord
  `spillway-orchestrator`, à la version installée, dans `~/.local/bin` ; le retirer supprime ce fichier si Spillway l'a
  installé.
- `request-runner <name>|--none` écrit ou retire `SPILLWAY_RUNNER`.
- `request-update <version>` remplace, dans `~/.local/bin`, les binaires notés par [`install`](install.md), et eux seuls.
  Un fichier modifié depuis n'est jamais remplacé. Pendant qu'un agent ou une commande de workspace tourne, il répond
  `busy` : redemandez plus tard. `environment info` donne la dernière dans `update`. Il n'y a pas de mise à jour
  automatique quotidienne sur un environnement local.

Les téléchargements faits par `request-update` et `request-roles` doivent être signés, comme pour le
[service de mise à jour](#le-service) : sans `/etc/spillway/release.pub`, que seul root écrit, ils répondent
`not_configured`.

## Dépôts et clés de déploiement

Une clé de déploiement par dépôt et par environnement, avec le droit d'**écriture**, ajoutée sur la forge à la main.
`spillway-env` n'appelle aucune API de forge et ne détient aucun jeton. github.com et gitlab.com (avec sous-groupes).

```bash
spillway-env repo prepare https://github.com/acme/demo-site   # prints the public key and the page
spillway-env repo clone https://github.com/acme/demo-site     # once the key is added
spillway-env repo list
spillway-env repo check demo-site            # what the forge accepts now
spillway-env repo move demo-site shop        # into the group "shop"; --root to move it back
spillway-env repo remove shop/demo-site      # the answer names the key to delete on the forge
```

`prepare --rotate` remplace une clé révoquée. Un projet est `<project>` ou `<group>/<project>`
([disposition](../../specs/spec-spillway-layout.md)) ; un nom seul doit être unique. Un projet qui a des workspaces ne peut
être ni déplacé ni supprimé. `remove` refuse aussi des changements non commités, des commits absents du dépôt distant et des
« stashes », sauf avec `--force` ; les documents de `briefs/` restent.

Les clés (`~/.ssh/repos/`), les alias (`~/.ssh/config.d/`) et les clés d'hôte épinglées des forges sont ceux de `repo-add`.
Les commandes qui changent quelque chose sont refusées pendant une migration, ou quand la machine n'est pas à la version
attendue de la disposition.

Arguments RPC : `url`, `rotate`, `project`, `force`, `group` (`null` pour la racine).

## Groupes et contexte partagé

Un groupe réunit les projets d'un même produit, avec une description et, si vous le voulez, un contexte partagé : un dépôt
cloné dans `<group>/context/`, que ses workspaces peuvent monter en lecture seule ([spec](../../specs/spec-groups.md)).

```bash
spillway-env group set shop --description "Site and API" --context https://github.com/acme/shop-context
spillway-env repo prepare https://github.com/acme/shop-context   # then add the key, without write access
spillway-env group sync shop --context https://github.com/acme/shop-context   # clones it; again later, to update it
spillway-env group list
spillway-env group set shop --description "Site and API" --no-context
```

`set` crée le groupe ou remplace les deux valeurs. Changer ou retirer le contexte supprime son clone, et sa clé quand rien
d'autre ne l'utilise ; la réponse nomme la clé à supprimer sur la forge. C'est refusé tant que le groupe a des workspaces
(`repo_in_use`), ou quand le clone contient un travail absent du dépôt distant (`worktree_dirty`). `sync` refuse aussi un tel
clone, et ne se lance jamais tout seul.

La description et le contexte sont gardés dans `<group>/.spillway-group`, où les agents peuvent écrire. `sync` prend donc le
dépôt que vous attendez, et refuse quand le fichier en nomme un autre (`invalid_request`) ; `updated_at` est une information, pas
une preuve.

Quiconque peut écrire dans le dépôt du contexte influence tous les projets du groupe : relisez ses modifications, et gardez sa
clé de déploiement en lecture seule.

Arguments RPC : `name`, `description`, `context` (une URL, ou `null`).

## Identité Git

```bash
spillway-env identity setup --github-email <address> --gitlab-email <address>
spillway-env identity status
eval "$(spillway-env identity export mistral/devstral-2@25.12)"   # or --human (operator)
```

`setup` fait refuser par Git un commit sans nom déclaré (`user.useConfigOnly`) et prendre l'adresse e-mail selon la forge du
dépôt distant. Les adresses ne sont jamais réaffichées. Le nom de l'opérateur est `SPILLWAY_OPERATOR` dans le fichier de
réglages. Les commits que `spillway` et l'application font sur le poste (adoption, changement de la définition) gardent
le nom que Git connaît ; s'il n'en a pas, ils prennent celui de l'opérateur, comme le donne `--human`.

Arguments RPC : `model` ou `human` (`identity.show`), `emails.github` et `emails.gitlab` (`identity.setup`).
`identity export` n'existe qu'en ligne de commande.

## Workspaces

```bash
spillway-env workspace up <project> <branch> [--base <ref>]
spillway-env workspace down <slug> [--force]
spillway-env workspace list [--project <project>]
spillway-env workspace show|stats <slug>
spillway-env workspace logs <slug> [--container <name>] [--tail <n>]
spillway-env worktree list [--project <project>]
spillway-env worktree remove <path> [--force]
spillway-env route list [--probe]
spillway-env route remove <host or URL>
```

`<project>` est `<project>`, `<group>/<project>` ou le chemin du clone. Dans une requête, les arguments ont les mêmes noms
(`repo`, `branch`, `base`, `slug`, `force`, `project`, `container`, `tail`, `path`, `probe`, `address`).

`up` crée le worktree, lance la commande `workspace.up` de `.spillway/project.toml` (une liste argv, lancée depuis le
worktree sans shell), contrôle les conteneurs, écrit la route et attend l'URL. L'appeler de nouveau relance la commande,
sans rien arrêter avant : la commande doit remplacer ce qui tourne déjà, par exemple avec
`podman compose up --detach --build --force-recreate`, sinon l'application peut garder son ancien code. La
commande reçoit `SPILLWAY_WORKSPACE_SLUG|NAME|HOST|URL`, `SPILLWAY_ENV_NAME`, `SPILLWAY_EDGE_NETWORK`,
`SPILLWAY_RUNNER` (vide sans runner) et `SPILLWAY_CONTAINER_CPUS|MEMORY|PIDS|CAPABILITIES`, dans un groupe dont le
[contexte partagé](#groupes-et-contexte-partagé) est cloné `SPILLWAY_GROUP_CONTEXT` (son dossier, à monter en lecture seule :
`--volume "$SPILLWAY_GROUP_CONTEXT:/context:ro"`), plus un environnement minimal (`HOME`, le `PATH` du système, la session
utilisateur) : rien d'autre de l'appelant. Son délai est le `timeout_seconds` du projet, sinon
`SPILLWAY_HOOK_TIMEOUT_SECONDS` (300), et jamais plus de `SPILLWAY_HOOK_TIMEOUT_MAX_SECONDS` (1800). Sans `workspace.up`, le
workspace n'est qu'un worktree et n'a pas d'URL.

L'objet workspace de `up`, `show` et `list` dit dans son champ `step` où en est un démarrage :
`worktree`, `containers` (la commande du projet ou les conteneurs déclarés, puis leur audit) ou `route`
(la route et l'attente de l'URL). Il est renseigné tant que l'état est `starting`, garde l'étape où un
démarrage s'est arrêté une fois qu'il est `failed`, et vaut `null` sinon. Un projet sans `workspace.up` ni
`workspace.containers` n'a que l'étape `worktree`. Un `spillway-env` plus ancien n'envoie pas ce champ, et un client ignore
une étape qu'il ne connaît pas.

Sur un environnement qui a un runner (`SPILLWAY_RUNNER`), `up` prépare aussi les runs du projet. Un échec à cette étape est un
avertissement, et le workspace démarre :

- Il donne à `runq-remote` le nom qu'a le projet sur le runner : `git config runq.project` dans le clone, que partagent tous les
  worktrees. C'est le `runs.project_name` de la définition de la branche par défaut, sinon le nom du projet. Un nom déjà mis à la
  main n'est remplacé que par un nom déclaré. Un nom que la file des runs n'accepte pas, ou qu'un autre projet de l'environnement
  porte aussi, donne l'avertissement `runner_project_unnamed`.
- Il crée le projet sur le runner et envoie les réglages de ses runs, ceux que montre `project run-settings`
  ([déclarer un projet](../../scripts/vps-dev-setup/README.md#run-queue-declare-a-project)). S'ils n'y arrivent pas en 20 s,
  l'avertissement est `runner_project_undeclared` et le runner garde ceux qu'il a. Il en va de même quand le runner garde ce nom
  pour un autre dépôt : déclarez `runs.project_name`.

Un projet dont les hooks choisissent entre un run local et le runner lit `SPILLWAY_RUNNER` dans sa commande `up` et écrit ce dont
ses propres outils ont besoin, par exemple une ligne dans son `.env`. Spillway n'écrit aucun fichier du projet, sauf son bloc
du [fichier d'environnement](#fichier-denvironnement-dun-workspace) que le projet déclare.

Un worktree dont le `.spillway/lock.toml` épingle un Spillway plus récent que ce `spillway-env` est refusé
(`project_requires_newer`) par `up`, `agent start`, `workspace.tests-start` et `workspace.changes` : mettez à jour
`spillway-env`. `down` et les autres commandes qui lisent ou nettoient continuent de fonctionner.

`up` et `down` ne lancent une commande qu'une fois que l'opérateur
[l'a approuvée](#approbation-des-commandes-du-projet), avec les scripts qu'elle lance.

Le compte opérateur (`SPILLWAY_OPERATOR_USER`, `spillway-operator` par défaut) ne lance ni agent ni commande de projet : sous
ce compte, `up`, `down`, `agent start` et `workspace tests-start` répondent `not_permitted`.

### Fichier d'environnement d'un workspace

Les personnes et les agents lancent des outils dans le worktree : une base de test, un serveur de développement. Deux
workspaces d'un même projet leur donneraient le même nom et le même port. Le projet déclare le fichier que lisent ses outils,
et `up` le remplit pour chaque workspace :

```toml
[workspace.env_file]
path = ".env"                     # ignored by Git

[workspace.env_file.variables]    # the names your tools read
TEST_STACK = "{name}_test"
TEST_DB_PORT = "{port:test-db}"
TEST_DB_URL = "postgres://localhost:{port:test-db}/test"
```

| Dans une valeur | Devient |
| --- | --- |
| `{slug}` | le slug |
| `{name}` | `ws-<slug>`, le début du nom des conteneurs, volumes et réseaux du workspace : `up` les contrôle et `down` les supprime |
| `{host}`, `{url}` | l'adresse du workspace, vide sans application |
| `{port:<étiquette>}` | un port libre entre 20000 et 29999 ; la même étiquette donne le même port |

- Le fichier est écrit à chaque `up`, avant la commande du projet, et aussi pour un workspace qui n'est qu'un worktree.
  Spillway remplace son propre bloc, entre deux lignes de commentaire, et garde le reste. Une variable redéfinie après le bloc
  l'emporte dans la plupart des outils.
- Un workspace garde ses ports jusqu'au `down` ; aucun autre workspace de l'environnement ne les reçoit. Spillway ne les
  réserve pas face aux autres programmes : il vérifie seulement que rien n'y écoute quand il les choisit. 20 étiquettes au plus.
- **Un conteneur du workspace peut publier ces ports, sur `127.0.0.1` seulement**, par exemple
  `127.0.0.1:${TEST_DB_PORT}:5432` dans un fichier compose. Tout autre port est refusé au prochain `up`
  (`posture_violation`), qui arrête le workspace : un port sans adresse, sur une autre adresse, choisi par le moteur, ou
  réservé par un autre workspace.
- **Nommez ce que vous lancez d'après `{name}`**, comme `TEST_STACK` ci-dessus : il suit les règles des conteneurs du
  workspace (limites, capacités, montages), et `down` le supprime avec ses volumes et réseaux. Avec un autre nom, `up` ne le
  contrôle pas et `down` le laisse sur l'environnement.
- **Mettez un `_` après `{name}`, pas un `-`.** Avec `{name}-test`, une branche `feat` et une branche `feat-test`
  prétendraient aux mêmes noms : le conteneur de la première serait contrôlé et supprimé avec la seconde. Aucun slug ne
  contient de `_`.
- **Un port publié est ouvert à tout programme de l'environnement**, y compris les agents des autres workspaces. Donnez un
  mot de passe à une base de test, et aucune donnée réelle.
- Git doit ignorer le fichier, et son dossier doit exister dans le dépôt. Un lien est refusé.
- Ne nommez pas le fichier dans `up`, `down` ou `reads` : leur approbation couvre le contenu des fichiers, et celui-ci diffère
  dans chaque workspace. Les variables ne sont pas non plus données à ces commandes comme variables d'environnement ; un outil
  qui lit le fichier les trouve.
- **Aucun secret ici** : la définition est commitée.

`up` échoue avec `not_configured` quand une de ces règles n'est pas respectée. Un `spillway-env` antérieur à
`workspace.env_file` refuse la définition : mettez d'abord à jour les environnements.

### Ce que les conteneurs d'un workspace ne peuvent pas prendre

**Seul le binaire Rust le fait.** Le `spillway-env` en Bash de
[scripts/vps-dev-setup/](../../scripts/vps-dev-setup/README.md), encore utilisé sur les environnements existants, n'applique
aucune de ces règles : rien n'y est refusé ni signalé, et elles n'y ont pas été portées.

Après la commande, `up` contrôle chaque conteneur du workspace selon la section 9 de
[la spec du moteur de conteneurs](../../specs/spec-container-engine.md). Aucun conteneur ne peut publier de port, sauf
[ceux réservés au workspace](#fichier-denvironnement-dun-workspace), sur `127.0.0.1`. Deux règles concernent ses voisins. Une violation
fait échouer le workspace (`posture_violation`), arrête ses conteneurs et retire sa route ; le message nomme le conteneur et
la raison.

**Politique de redémarrage.** Les politiques de redémarrage ne sont pas permises dans un workspace : aucun conteneur ne peut
en avoir (`always`, `unless-stopped`, `on-failure`). **Un projet dont le fichier compose utilise `restart:` doit le retirer**
(ou le mettre à `"no"`) avant son prochain `up`, qui échoue sinon. La politique d'un conteneur refusé est retirée avant son
arrêt : un `up` suivant qui ne fait que redémarrer le même conteneur passe donc ; un conteneur recréé depuis un fichier
compose inchangé est refusé de nouveau. Si la politique ne peut pas être retirée, le message le dit, et vous supprimez le
conteneur vous-même.

**Noms.** Un conteneur ne peut avoir, sur aucun réseau, le nom ou l'alias d'un autre workspace (`ws-<other>…`). `up` regarde
aussi tous les conteneurs en marche du réseau partagé : celui qui prend un nom de ce workspace sans lui appartenir, ou qui
n'appartient à aucun workspace et prend le nom d'un autre, est arrêté aussi.

**Écrire hors du workspace.** Un conteneur ne peut écrire que dans le worktree du workspace et dans les volumes du
workspace : ceux nommés d'après lui (`ws-<slug>_…`), étiquetés pour lui, ou anonymes et créés par ses conteneurs. Tout autre
montage en écriture est refusé, quel qu'il soit : un dossier de l'environnement, le dossier `.git` du clone, un volume de
cache partagé par plusieurs workspaces. Montez-le en lecture seule, ou donnez le sien à chaque workspace.

**Montages.** Aucun conteneur ne peut monter, en lecture seule ou non :

- `~/.ssh` ;
- quoi que ce soit sous `/run` ou `/var/run` ;
- un dossier de Spillway : `~/spillway` (ou `SPILLWAY_ROOT`), `~/.config/spillway`, `~/.local/state/spillway`,
  `~/.cache/spillway`, `/etc/spillway`, `/var/lib/spillway`, `/var/cache/spillway`, `/var/log/spillway`,
  `/usr/local/lib/spillway` ;
- un dossier qui contient l'un d'eux (le dossier personnel, `/`), ou un lien qui y mène ;
- le stockage du moteur, ou le volume d'un autre workspace : un volume nommé ou étiqueté pour lui, ou un volume anonyme que
  ses conteneurs ont monté en premier. Si le conteneur d'un workspace refusé traîne encore et tient un tel volume, le message
  le nomme : supprimez-le.

Les exceptions sont le worktree du workspace lui-même et, pour un projet d'un groupe, le dossier `context/` du groupe, en
lecture seule.

Un dossier que nomment les options d'un volume (`device`, `lowerdir`, `upperdir`, `workdir`) est jugé comme un montage. Une
option de volume que Spillway ne connaît pas n'affiche qu'un avertissement `shared_mount`.

**Partagés en lecture seule, avec un simple avertissement.** Ces deux-là ne font pas échouer le workspace quand ils sont
montés **en lecture seule** : `up` affiche un avertissement `shared_mount` et continue.

- Le dossier `.git` du clone du projet (`<root>/<project>/repo/.git`), bien qu'il soit dans un dossier de Spillway. Il montre
  toutes les branches du projet.
- Un volume qu'aucun nom ni aucune étiquette ne donne à un workspace, monté aussi par un autre (un cache de paquets que vous
  remplissez vous-même, par exemple).

**Un projet qui utilise un montage ou un nom refusé doit s'adapter** avant son prochain `up` : copiez ce qu'il lui faut dans
le worktree au lieu de le monter depuis le dossier personnel, et gardez ses volumes Compose préfixés du nom du workspace (le
défaut quand le projet Compose est `SPILLWAY_WORKSPACE_NAME`). Un volume partagé exprès a besoin d'un nom qui ne commence pas
par `ws-`, et se monte en lecture seule.

`up` et `down` affichent leur avancement avant le résultat : des lignes d'événement avec `--json` ou `rpc`, sinon des messages
sur stderr. Ils continuent quand l'appelant cesse de lire ; `workspace show` donne l'issue. `down` refuse un worktree avec des
fichiers non commités ou non suivis, sauf avec `--force`, et garde la branche. Les codes de sortie et d'erreur sont ceux du
contrat.

En ligne de commande, `up` et `down` se lancent depuis le worktree du workspace visé, depuis le clone principal de son projet,
ou depuis un dossier hors de tout clone et worktree (les sous-dossiers comptent, les liens sont résolus). Depuis un autre projet
ou un autre workspace, ils sont refusés avec `session_mismatch` avant tout changement ; `details.session` et `details.target`
donnent les deux côtés. Les appels `rpc` ne sont pas contrôlés. Cela rattrape l'erreur d'un agent, pas un agent hostile, qui
peut changer de dossier. Les refus sont inscrits au [journal des appels](#journal-des-appels).

Comme les commandes `repo` qui changent quelque chose, `up`, `down`, `worktree remove` et `route remove` sont refusés pendant
une migration, ou quand la machine n'est pas à la version attendue de la disposition. Pendant que `up` crée un worktree, les commandes
`repo` qui changent quelque chose répondent `busy`.

`down` ne retire que ce qui est au workspace. Un conteneur qui porte son nom (`ws-<slug>…`) mais est étiqueté comme
infrastructure partagée ou pour un autre workspace est laissé en place, et peut faire échouer un `up` ultérieur : `down` le
nomme dans un avertissement `container_kept`, et un `up` en échec le nomme dans son message et dans `details.containers_kept`.
S'il est un reste, supprimez-le avec le moteur de conteneurs.

L'état est dans `~/.local/state/spillway/`. Les workspaces faits par l'outil Bash ne sont ni listés ni repris, mais ils comptent
dans la limite et rien de ce qui est à eux n'est touché : supprimez-les avec l'outil Bash.

## Agents

```bash
spillway-env agent start <slug> --role <role> --provider <name> --model <model> \
    --brief-file <path> --attempt <n> --timeout-seconds <n> [--top-level] --actor operator
spillway-env agent show|stop <slug>
spillway-env agent logs <slug> [--tail <n>]
spillway-env workspace changes <slug> --base <ref>
spillway-env provider check [--test] [--provider <name>]
spillway-env provider show
spillway-env provider set <name> --from <file|-> [--dry-run] --actor operator
spillway-env provider set-key <name> --actor operator     # the key on standard input
spillway-env provider remove <name> --actor operator
```

En RPC, `agent.start` prend `slug`, `role`, `provider`, `model`, `brief` (64 Kio au plus), `attempt`, `timeout_seconds` (86400
au plus) et `top_level` (facultatif). Il ne prend ni argv ni variable d'environnement. `agent.start` et `agent.stop` sont refusés à un acteur autre que
`operator` ou `orchestrator`.

**Isolation.** Les agents tournent directement sur l'environnement, sous le compte partagé des agents
(`agents.isolation = "standard"`, le défaut), ou chacun dans un [sandbox](#agents-dans-un-sandbox) (`"sandbox"`) ou dans [son
propre conteneur](#agents-en-conteneur) (`"container"`). La
définition est lue sur la branche de base par défaut (telle que récupérée en dernier) et dans le worktree du workspace : il
suffit que l'une des deux demande une isolation, et le mode de la branche de base l'emporte. Quand l'une d'elles ne peut pas être lue, `agent start` répond
`not_configured` ; il ne se rabat jamais sur l'environnement. La vérification `isolation` d'`environment check` échoue quand des
projets `standard` côtoient des projets isolés : un agent du compte partagé peut atteindre tous les worktrees.

**Quand l'isolation est exigée.** `agent start` répond `not_permitted` pour un agent `standard` :

- d'un dépôt auquel l'opérateur ne fait pas confiance. **Aucun n'est fiable par défaut** : déclarez ceux qui le sont avec
  [`trust add`](#dépôts-fiables). L'origine du clone dit de quel dépôt il s'agit ;
- d'une tâche au niveau le plus haut de la matrice (`--top-level`, que passe l'orchestrateur), quand l'environnement est
  partagé : un poste, plusieurs projets, ou d'autres rôles que `dev` seul. Déclarez `SPILLWAY_ROLES=dev` sur un
  environnement qui ne sert qu'un projet.

Pour continuer, mettez le projet dans un sandbox ou un conteneur ([`spillway project mode`](projects.md#mode-des-agents)) et
fusionnez la pull request, ou déclarez le dépôt fiable si c'est tout ce qui manque. `repo list --json` donne la règle de chaque
projet (`isolation_required` : `never`, `top_level`, `always`). La vérification `isolation` échoue tant qu'un projet non fiable
est en `standard`, et nomme les dépôts fiables qui ne sont pas sur l'environnement. La vérification `settings` échoue sur un nom
en `SPILLWAY_` mal orthographié.

**Les fournisseurs** sont configurés par l'opérateur dans `providers.toml`, à côté du fichier de réglages
(`/etc/spillway/providers.toml`, à root, sur un environnement distant ; `~/.config/spillway/` sur un environnement local) :

```toml
[providers.example]
command = ["/usr/local/bin/example-agent", "{model}", "{role}", "{instructions}"]
test = ["/usr/local/bin/example-agent", "--version"]   # optional
quota = "40 requests a minute"                             # optional
note = "Prompts are recorded"                              # optional

[providers.example.models]                                 # optional
"example/large@2026-01-01" = "large-1"
```

`models` donne, par identifiant de la matrice, le nom sous lequel l'outil connaît le modèle : `{model}` devient ce
nom. Un modèle absent de cette table est transmis tel que la matrice l'écrit. `SPILLWAY_MODEL` reste l'identifiant de
la matrice.

`quota` et `note` sont des mots de l'opérateur sur le fournisseur : l'application de bureau les affiche tels
quels, et rien ne les interprète. Chacun tient en une ligne de 200 caractères au plus, et ne contient jamais de
secret. Un `spillway-env` qui ne connaît pas ces clés, ou `models`, refuse un fichier qui les contient : mettez-le à jour
d'abord.

Le programme est un chemin absolu ou un nom de `/usr/local/bin`, `/usr/bin` ou `/bin` ; il n'y a pas de shell. Un argument qui
vaut exactement `{model}`, `{role}` ou `{instructions}` est remplacé. Le programme reçoit :

- **ses instructions** : `.spillway/agent-instructions.md`, la définition de l'agent (`.spillway/agents/<key>.md`), puis la
  surcouche du projet. `{instructions}` devient le chemin d'un fichier qui les contient, pour un programme qui en prend un
  (son prompt système, par exemple). Sans cet argument, elles précèdent le brief sur l'entrée standard ;
- le brief sur son entrée standard, le worktree du workspace comme dossier courant ;
- un environnement vidé, avec `HOME`, `PATH`, `SPILLWAY_MODEL`, `SPILLWAY_AGENT_ROLE`, `SPILLWAY_AGENT_ATTEMPT`,
  `SPILLWAY_AGENT_REPORT`, `SPILLWAY_AGENT_SESSION`, `SPILLWAY_WORKSPACE_SLUG` et l'identité Git du modèle. Les clés des
  fournisseurs sont l'affaire du programme : Spillway n'en transmet aucune.

Les instructions sont lues sur la branche de base par défaut : ce qu'une branche y change n'atteint aucun agent avant sa
fusion, pas même celui qui la relit. Les outils que liste une définition ne sont pas imposés : seuls le programme du
fournisseur et l'isolation le peuvent. `agent start` répond `not_configured` quand la surcouche déclarée par la définition du
projet manque ou ne peut pas être lue ; un projet sans la définition de l'agent a une ligne dans le journal de la session. Un
`spillway-env` plus ancien que cet argument transmet `{instructions}` tel quel : mettez-le à jour d'abord.

**La session** est détachée : elle continue quand l'appelant ou sa connexion a disparu. Une par workspace (`busy`), et
`workspace down` est refusé avec `busy` tant qu'elle vit, forcé ou non : le message dit de faire d'abord `agent stop`.
`agent start` et `agent stop` sont pour les acteurs `operator` et `orchestrator` ; l'acteur est déclaré, pas vérifié. Son délai
la tue. `agent stop` met fin à tous les processus de la session.

**Son résultat** (`agent show`) : `state` (`running`, `exited`), `outcome`, `exit_code`, `started_at` (`null` : jamais de
session), `finished_at`, `attempt`, `role`, `provider`, `model`. L'issue suit le code de sortie : 0 `done`, 3 `gave-up`, 4
`quota`, toute autre valeur, un signal ou le délai `error`. `tokens_in` et `tokens_out` valent `null` sauf si le programme écrit
`{"tokens_in":1,"tokens_out":2}` dans le fichier que nomme `SPILLWAY_AGENT_REPORT`. La session tourne sous le même compte que
son rapport et son journal : les deux sont ce qu'elle dit, pas une preuve.

`agent logs` donne les dernières lignes de la sortie standard et d'erreur (200 par défaut, 5000 au plus ; les 2 à 4 derniers Mio
sont gardés), telles quelles : **non fiables**.

`workspace changes` donne le `commit` de tête et son `subject`, si le worktree est `clean`, le nombre de `dirty_files` dont
le travail n'est dans aucun commit, le nombre de `commits` que `base` n'a pas
(`origin/<base>` quand le clone l'a), et les `files` commités depuis que la branche l'a quittée, avec les lignes `added` et
`removed` (`null` pour un fichier binaire). Il ne récupère rien.

`provider check` donne par fournisseur `configured` (son programme est là) et `responds` (`null` sauf avec `--test`, qui lance sa
commande `test` ; avec `--provider`, seulement celle de ce fournisseur ; les essais
se font en même temps, et un essai de plus de 40 secondes ne répond pas), avec son `quota` et sa `note` quand le fichier
les a.

`provider show` les décrit, avec les noms de domaine d'`egress.toml`. Aucune clé n'est jamais montrée : seulement si le
compte des agents peut lire son fichier. En RPC, `look_for` est une liste de programmes à trouver, qui ne sont pas lancés.

**Les modifier.** Sur un environnement local, `provider set` écrit un fournisseur et laisse les autres lignes et les
commentaires du fichier tels quels. Il lit un objet JSON, depuis un fichier ou l'entrée standard :

```bash
spillway-env provider set example --from - --actor operator <<'JSON'
{"command": ["~/bin/example-agent", "--model", "{model}"],
 "test": ["~/bin/example-agent", "status"],
 "models": {"example/large@2026-01-01": "large-1"},
 "container": {"program": "~/bin/example-agent", "command": ["/agent", "--model", "{model}"],
               "key": "EXAMPLE_API_KEY", "key_file": "~/.config/spillway/keys/example"},
 "domains": ["api.example.com"]}
JSON
```

- `--dry-run` vérifie tout et donne les lignes exactes, sans les écrire.
- `domains` s'ajoute à `egress.toml`. Aucun domaine n'est jamais retiré : un autre fournisseur peut en avoir besoin.
- Une valeur qui ressemble à une clé est refusée. Une clé passe par `provider set-key`, qui la lit sur l'entrée
  standard et l'écrit dans `~/.config/spillway/keys/<name>`, lisible par ce seul compte. Elle n'est dans aucun
  argument, aucun journal, aucun dépôt.
- `provider remove` supprime aussi ce fichier de clé, et laisse tout autre fichier.

Sur un environnement distant, un fournisseur est une commande que les agents lancent, donc le fichier est à root : ces
commandes répondent `not_permitted`, sauf `set --dry-run`, qui donne à root ce qu'il doit écrire. L'application de
bureau ([Configuration › Fournisseurs de modèles](guide/tasks.md#fournisseurs-de-modèles)) montre les étapes.

### Dépôts fiables

Les agents d'un dépôt fiable peuvent tourner en mode `standard`, sans isolation : ils atteignent alors tout ce que le compte des
agents atteint sur cet environnement, y compris les autres dépôts et leurs clés de déploiement.

```bash
ssh dev spillway-env trust list                                          # any account
ssh dev-operator spillway-env trust add github.com/acme/demo-site        # the operator account
ssh dev-operator spillway-env trust remove github.com/acme/demo-site
```

Un dépôt s'écrit `github.com/owner/repo`, un seul à la fois, sans joker ; la casse est ignorée. Il peut être déclaré fiable avant
d'être cloné, et le reste après `repo remove` : retirez aussi sa confiance. Retirer la confiance n'arrête aucune session en cours.

**Sur un environnement distant, la liste appartient au compte opérateur**, comme les
[approbations](#approbation-des-commandes-du-projet) : `/var/lib/spillway/operator/trusted-repos.json`, lue sous les mêmes
conditions. `trust add` et `trust remove` répondent `not_permitted` à tout autre compte, quoi que dise `--actor`. Avec une liste
illisible, ou qu'un autre compte aurait pu écrire, aucun dépôt n'est fiable, et la vérification `isolation` dit pourquoi.

Tant que le compte opérateur n'a pas modifié la liste une première fois, c'est `SPILLWAY_TRUSTED_REPOS`, dans les réglages de
root, qui en tient lieu : `github.com/owner/repo`, séparés par des virgules. Cette première modification garde les dépôts du
réglage ; si sa valeur est invalide, la modification est refusée (`not_configured`) jusqu'à ce que root la corrige. **Ensuite, le
réglage n'est plus lu**, et la vérification `isolation` demande de le retirer.

**Sur un environnement local, la liste est ce réglage**, qu'écrit `trust add|remove --actor operator`. Vous et les agents y partagez
un compte : la liste est un rappel, pas un contrôle.

Arguments RPC de `trust.add` et `trust.remove` : `repository`. Les trois commandes répondent :

```json
{"repositories":["github.com/acme/demo-site"],"source":"operator","shared":true,"problem":null}
```

`source` vaut `operator`, ou `settings` pour `SPILLWAY_TRUSTED_REPOS`. `shared` dit si une tâche au niveau le plus haut exige quand
même une isolation pour ces dépôts ; il vaut `null` sous le compte opérateur, qui ne peut pas regarder les projets. `problem` dit
pourquoi la liste ne peut pas servir.

### Agents en conteneur

Pour un projet dont la définition a `agents.isolation = "container"` et une image épinglée par empreinte (`agents.image`, ou
l'image du rôle). `agent start` répond `not_configured`, en disant ce qui manque, tant que l'opérateur n'a pas fait ceci :

1. **Images.** Récupérez l'image du projet et celle de la passerelle avec le moteur de conteneurs, sous le compte des agents.
   `spillway-env` n'en récupère jamais. L'image du projet doit avoir `/bin/sh`.
2. **Fournisseur.** Dites comment le fournisseur tourne dans un conteneur, dans `providers.toml` :

   ```toml
   [providers.example.container]
   program = "/opt/example-agent"           # the file or the folder of the program, seen at /agent
   command = ["/agent/bin/example", "{model}", "{role}", "{instructions}"]
   key = "EXAMPLE_API_KEY"                  # optional: the variable that gets the key
   key_file = "/etc/spillway/keys/example"  # readable by the agent account
   ```

   Le dossier du programme est monté en lecture seule et rien de plus large n'est accepté : ni un dossier personnel, ni `/usr`,
   ni `~/.config`.
3. **Noms de domaine.** Listez ce que les agents peuvent atteindre dans `egress.toml`, à côté du fichier de réglages (à root sur
   un environnement distant). Sans ce fichier, rien n'est joignable, pas même le fournisseur.

   ```toml
   domains = ["api.example.com", "*.docs.example.com"]
   ```

**Ce que l'agent a** : le worktree dans `/workspace`, son programme, ses instructions (un fichier en lecture
seule) et son brief sur l'entrée standard, sa clé, les variables
listées plus haut, `/tmp` et son dossier personnel en mémoire. **Ce qu'il n'a pas** : les données de Git (aucune commande `git`
ne marche), les autres dossiers, le moteur, une route vers un réseau. Le HTTPS passe par la passerelle (`HTTPS_PROXY`), sur le
port 443 des noms listés seulement. Chaque refus se retrouve dans `agent logs`.

**Son travail est commité pour lui**, sur l'environnement, une fois son conteneur disparu et seulement quand il finit avec le
code 0. Le message est `commit_message` dans le fichier que nomme `SPILLWAY_AGENT_REPORT`
(`{"tokens_in":1,"tokens_out":2,"commit_message":"feat: …"}`, 4000 octets au plus). Sinon ses changements restent dans le
worktree, pour la tentative suivante. Les dépôts qu'il a créés sont laissés de côté.

**Limites** :

- `workspace.up` et `workspace.down` du projet ne tournent pas : ce sont des commandes libres, sur des fichiers qu'un agent a
  écrits. Le projet [déclare ses conteneurs](#application-dun-projet-isolé) à la place. `workspace up` répond
  `not_configured` quand il ne déclare qu'une commande.
- Un projet avec des sous-modules est refusé.
- `agent logs` donne les 5000 dernières lignes une fois la session finie.
- Un domaine listé est une sortie pour tout ce que l'agent peut lire. Gardez une liste courte.
- Les filtres de la configuration Git de l'environnement, comme LFS, tournent sur des fichiers que l'agent a écrits.

### Agents dans un sandbox

Pour un projet dont la définition a `agents.isolation = "sandbox"`. L'agent utilise les programmes installés sur
l'environnement, sans image, et voit les mêmes fichiers et la même sortie que [dans un conteneur](#agents-en-conteneur) :
`/workspace`, `/agent`, les noms de domaine listés seulement, son travail commité pour lui. Le `/usr` de l'environnement est en
lecture seule ; les dossiers personnels, `/run` et les réglages n'existent pas pour lui. Linux seulement. Sous
WSL 2, ce mode n'a pas encore été essayé : on ne sait pas si un agent peut lancer un programme Windows, qui tournerait hors du
sandbox. D'ici là, désactivez cette possibilité : `enabled=false` sous `[interop]` dans `/etc/wsl.conf`.

L'opérateur prépare l'environnement une fois. D'ici là, `agent start` répond `not_configured` en disant ce qui manque, et
`environment check` le dit aussi dès qu'un projet demande ce mode :

1. **bubblewrap** 0.8 ou plus récent (paquet `bubblewrap`), et une session du gestionnaire de services pour le compte des agents
   (`loginctl enable-linger`), qui applique les limites (`SPILLWAY_AGENT_CONTAINER_*`).
2. **Sur Ubuntu 24.04**, AppArmor l'interdit par défaut. Ubuntu 26.04 l'autorise déjà : n'y ajoutez rien. Sur 24.04, autorisez ce
   seul programme, en root, dans
   `/etc/apparmor.d/bwrap`, puis lancez `apparmor_parser -r /etc/apparmor.d/bwrap` :

   ```
   abi <abi/4.0>,
   include <tunables/global>
   profile bwrap /usr/bin/bwrap flags=(unconfined) {
     userns,
   }
   ```

   Ne levez pas la restriction pour tout le système.
3. **Fournisseur et noms de domaine** : `[providers.<name>.container]` et `egress.toml`, comme
   [pour les conteneurs](#agents-en-conteneur). Aucune image n'est nécessaire.
4. **Outils installés hors de `/usr`** : listez leurs dossiers dans `sandbox.toml`, à côté du fichier de réglages (à root sur un
   environnement distant). Chaque sandbox de l'environnement les voit, en lecture seule, au même chemin. Un projet ne peut pas en
   ajouter.

   ```toml
   folders = ["/opt/node-22", "/home/agent-account/.rustup"]
   path = ["/opt/node-22/bin"]                                  # before the system's, in PATH
   env = { RUSTUP_HOME = "/home/agent-account/.rustup" }
   ```

   Un dossier qui contient plus que des programmes est refusé : un dossier personnel, `/etc`, `/opt`, `~/.config`, `~/.cargo`
   (son `bin` est accepté). Un dossier absent aussi.

**Limites**, en plus de [celles des conteneurs](#agents-en-conteneur) :

- L'agent peut lire tout `/usr` : n'y mettez aucun secret. Deux projets partagent les versions de ses outils.
- Il parle directement au noyau de l'environnement : gardez-le à jour.
- `/tmp` et le dossier personnel sont en mémoire, 256 Mio chacun, et comptent dans la limite de l'agent.
- Seuls les programmes 64 bits de l'environnement fonctionnent.
- Les applications du projet sont des conteneurs, et demandent le moteur de conteneurs.

### Application d'un projet isolé

`workspace up` crée les conteneurs que le worktree déclare :

```toml
[workspace.containers.app]
image = "docker.io/library/node:22@sha256:<digest>"
command = ["npm", "run", "dev"]
worktree = "read-write"      # the branch's files, in /workspace
port = 3000                  # this container serves the URL; exactly one does
tmpfs = ["/tmp"]

[workspace.containers.db]
image = "docker.io/library/postgres:17@sha256:<digest>"
env = { POSTGRES_HOST_AUTH_METHOD = "trust" }
volumes = { data = "/var/lib/postgresql/data" }
tmpfs = ["/run/postgresql", "/tmp"]
capabilities = ["CHOWN", "DAC_OVERRIDE", "FOWNER", "SETGID", "SETUID"]
```

- **Images.** L'opérateur les télécharge, sous le compte des agents, avec celle de la passerelle. `workspace up`
  nomme celle qui manque.
- **Réseau.** Les conteneurs se joignent par leur nom (`db:5432`), et ne joignent rien d'autre : ni Internet, ni
  un autre atelier, ni l'environnement. L'application doit écouter sur toutes les interfaces (`0.0.0.0`).
  Installez les dépendances dans le worktree avec l'agent, dont la passerelle laisse passer les noms de
  domaine listés.
- **Fichiers.** La racine est en lecture seule. Donnez un volume ou un `tmpfs` à chaque dossier dans lequel on
  écrit. Le `workspace up` suivant garde les volumes, `workspace down` les supprime.
- **Limites.** Chaque conteneur a celles de l'environnement (`SPILLWAY_WORKSPACE_CONTAINER_*`).
  `[workspace.limits]` peut les baisser, pas les augmenter. Tous ensemble, ils restent aussi sous le plafond de
  l'atelier (`SPILLWAY_WORKSPACE_CPUS`, `SPILLWAY_WORKSPACE_MEMORY`), quel que soit leur nombre : au-dessus, le
  noyau arrête un de leurs processus, et le moteur ne dit pas toujours que la mémoire en est la cause. Le
  nombre de processus n'est limité que par conteneur.
- **Démarrage.** Celui qui sert l'URL démarre en dernier, sans attendre que les autres soient prêts : il doit
  réessayer jusqu'à ce qu'ils le soient. Un conteneur qui s'arrête n'est pas redémarré.
- `workspace up` répond `busy` pendant qu'un agent travaille dans l'atelier.
- **Retour à `standard`.** Le `workspace up` suivant supprime ces conteneurs, puis lance la commande du projet. Les
  volumes restent jusqu'à `workspace down`.

Ces conteneurs reçoivent `SPILLWAY_WORKSPACE_SLUG`, `SPILLWAY_WORKSPACE_HOST` et `SPILLWAY_WORKSPACE_URL`.
Aucune approbation n'est demandée : rien du projet ne tourne sur l'environnement.

## Définition et tests de la branche de base

```bash
spillway-env project definition <project> [--base <branch>]
spillway-env project run-settings <project> [--base <branch>]
spillway-env workspace tests-start <slug> --base <branch>
spillway-env workspace tests-show <slug> [--tail <n>]
```

`project definition` donne le `commit` de la branche de base (par défaut celle du dépôt distant), le texte de
`.spillway/project.toml` (`null` quand il n'y en a pas) et les `overlays` d'agents qui s'y trouvent. Il ne lit que ces fichiers,
dans les objets de Git : l'appelant ne nomme aucun chemin, aucun lien n'est suivi, une surcouche déclarée hors de `.spillway/` ou
de plus de 32 Kio est listée dans `omitted`. `lock` vaut `null` quand la branche n'a pas de `.spillway/lock.toml`, sinon
`{"version": …}`, la version de Spillway qu'il épingle (`null` quand le fichier n'en donne pas). `rules` est le texte de
`.spillway/rules.toml`, `null` quand il n'y en a pas. `--fetch` met d'abord le clone à jour.

`project run-settings` donne la façon dont un runner prépare les runs du projet, d'après la section `runs` de cette même
définition : `runner_project` (son nom sur le runner), `repository` (de quel dépôt il s'agit, d'après
l'`origin` du clone, `null` quand c'est un chemin local), `prepare`, `env` et `env_template` (`path` et `content`, 64 Kio au plus).
Sans `--json`, il affiche `input`, ce que `runq-remote declare` envoie au runner.

`workspace tests-start` (opérateur, orchestrateur ; l'acteur est déclaré, pas vérifié) lance `tests.unit.command` puis
`tests.e2e.command` de la définition **de la branche de base**, par `runq-remote` depuis le worktree, en arrière-plan. Chaque
commande a besoin de l'approbation de l'opérateur, comme `up` et `down` (`project approve`, noms `tests.unit` et `tests.e2e`), qui
couvre les fichiers que nomme son argv. Le worktree doit être propre. `tests-show` donne `state` (`running`, `exited`), le `commit`
testé, la fin de la sortie et l'`outcome` :

| `outcome` | Sens |
| --- | --- |
| `passed` | toutes les commandes déclarées ont fini avec le code 0 |
| `none` | le projet ne déclare aucun test |
| `red` | une commande est allée au bout avec un code autre que 0, quel qu'il soit : le runner a dit `runq: end of …: code N, done` |
| `runner_unreachable` | code 69 sans cette ligne : rien n'a tourné |
| `timeout`, `cancelled` | code 124 ou 130 sans cette ligne |
| `error` | `runq-remote` ou le runner a échoué (requête refusée, tout code sans la ligne de fin du runner), ou le run a été perdu |

### Les tests sans runner

Sur un poste sans runner rattaché (`SPILLWAY_RUNNER` absent, pas de `runq-remote`), `workspace tests-start` lance les mêmes
commandes dans un conteneur de cette machine. Un runner passe toujours devant dès qu'il y en a un, et un environnement distant
ne le fait jamais. Les runs des règles ont toujours besoin d'un runner.

À faire une fois :

1. une image dans la définition, sur la branche de base : `runs.image`, sinon `agents.image`, épinglée par son empreinte, avec les
   outils du projet dedans ;
2. cette image et celle de la passerelle sur la machine : rien n'est téléchargé tout seul. L'erreur nomme celle qui manque, par
   exemple `podman pull <image>` ;
3. les noms de domaine que joignent `runs.prepare` et les tests, comme le registre d'un gestionnaire de paquets, dans
   `egress.toml` ([agents en conteneur](#agents-en-conteneur)).

Chaque run a sa propre copie du commit testé, supprimée à la fin : `runs.prepare` d'abord, puis les commandes, avec `runs.env` et
`runs.env_template` comme sur un runner. Un seul run à la fois pour toute la machine, les autres attendent leur tour. Les limites
sont celles d'un agent (`SPILLWAY_AGENT_CPUS`, `_MEMORY`, `_PIDS`), et une commande est arrêtée après 3 heures. La sortie est là une
fois la commande finie.

**Ce que le conteneur n'a pas** : les fichiers que Git ne connaît pas (`.env`, clés), les données de Git (aucune commande `git` ne
marche), tout autre dossier, l'application du workspace, le moteur, et une route vers un réseau autre que les noms listés. Des tests de
bout en bout doivent démarrer ce qu'ils testent.

## Runs des règles

Utilisés par l'orchestrateur pour les [règles](orchestrator.md#règles) d'un projet :

```bash
spillway-env project refs <project>
spillway-env rule start <project> <rule> --base <branch> --commit <sha> --id <id>
spillway-env rule show <id> [--tail <n>]
```

`project refs` liste les branches et les pull requests de la forge avec leur commit (`git ls-remote`, avec la clé de déploiement).
`rule start` (opérateur, orchestrateur) lance le `run` de la règle, lu **sur la branche de base**, sur le commit donné par
`runq-remote`, en arrière-plan et dans un worktree à lui : il ne prend pas de workspace et ne laisse pas de branche. Le même `id`
une seconde fois ne démarre rien de plus. `rule show` donne le `state`, l'`outcome`, l'`exit_code` et la fin de la sortie, comme
`tests-show`. Un run est oublié après 7 jours.

## Approbation des commandes du projet

L'approbation se fait en deux temps. La première commande montre les commandes et une empreinte unique de ce qu'elle montre (le
projet, chaque argv et les fichiers couverts), et n'approuve rien. Lisez-les, **ainsi que les fichiers**, puis lancez la seconde avec
cette empreinte : tout est lu une fois, comparé, et ce qui a été comparé est enregistré. Si une commande ou un fichier a changé
depuis votre lecture, rien n'est approuvé (`command_not_approved`) : relisez.

**Sur un environnement distant, les approbations appartiennent au compte opérateur**
([`SPILLWAY_OPERATOR_USER`](../../scripts/vps-dev-setup/README.md#operator-account)). Les deux dossiers personnels sont fermés l'un à
l'autre : le compte des agents remet donc une copie, et l'opérateur approuve cette copie depuis son poste (`dev` et `dev-operator`
sont les deux comptes de la même machine) :

```bash
ssh dev spillway-env project review demo-site --contents --json > review.json
ssh dev-operator spillway-env project approve --from - < review.json    # read what it shows
ssh dev-operator spillway-env project approve --from - --fingerprint <shown> < review.json
```

- `project review [<project>] [--workspace <slug>] [--pending] [--contents]` ne change rien. Elle donne les commandes d'un projet, ou
  de tous les projets et workspaces, avec les fichiers qu'elles couvrent ; `--pending` garde celles qui ne sont pas approuvées,
  `--contents` ajoute le texte des fichiers.
- **Lisez la sortie de la commande de l'opérateur, pas le fichier ni ce qu'affiche `review`** : tout ce que donne le compte des agents
  peut être falsifié. `approve --from` calcule lui-même chaque empreinte à partir de la copie qu'il affiche. Il montre le contenu des
  fichiers, caractères de contrôle rendus visibles ; un fichier qui n'est pas du texte, ou trop grand, n'est donné que par son
  SHA-256, et c'est écrit. Une copie qui omet le contenu d'un autre fichier est refusée.
- Ce qui est approuvé est ce qui a été affiché. Si la copie mentait, ce que l'environnement lance ensuite a une autre empreinte et
  n'est pas approuvé.
- Une copie peut contenir les commandes de plusieurs projets : une seule empreinte approuve tout le lot, ou rien.
- Supprimer ou déplacer un dépôt met de côté ses approbations passées. Cette trace appartient au compte des agents, qui peut
  l'annuler : ce qui revient alors n'est que ce que l'opérateur avait bien approuvé.
- `--actor operator` n'y donne aucun droit : tout autre compte reçoit `not_permitted`.

Les approbations sont dans `/var/lib/spillway/operator/approvals.json`, que tous les comptes lisent et que seul l'opérateur écrit.
`setup`, lancé par root, crée ce dossier, et refuse un compte opérateur qui serait aussi celui des agents. Une approbation ne compte
que si le dossier, son parent et le fichier appartiennent à ce compte ou à root, et que ni leur groupe ni les autres ne peuvent les
écrire ; un lien n'est pas suivi. Tout autre cas vaut « non approuvé ». La vérification `approvals` d'`environment check` dit ce qui
ne va pas. **Les approbations données avant cette version ne sont pas reprises : approuvez de nouveau les commandes.**

**Sur un environnement local**, tout tourne sous un seul compte :

```bash
spillway-env project approve <project> [--workspace <slug>] --actor operator
spillway-env project approve <project> [--workspace <slug>] --fingerprint <fingerprint> --actor operator
```

`--from` y fonctionne aussi, avec `--actor operator` : il n'approuve que les commandes de la copie, comme le fait
l'[application de bureau](desktop.md#approuver-des-commandes).

L'acteur y est déclaré, pas vérifié, et les approbations sont dans `~/.local/state/spillway/approvals.json`. Cela empêche un
changement non relu de tourner ; c'est un rappel, pas une protection contre un agent du même compte. N'y laissez pas l'orchestrateur
tourner sans surveillance.

Une commande `workspace.up` ou `workspace.down` ne tourne sur un environnement que si son argv exact, avec le contenu des fichiers
qu'elle couvre, y a été approuvé. La commande d'une règle (`rules.<name>`) suit la même règle, avec les fichiers tels qu'ils sont au
commit sur lequel elle tourne. Sinon elle ne tourne jamais :

- `up` échoue avec `command_not_approved` et laisse un workspace `failed` avec son worktree. `details` contient `project`,
  `command`, `argv`, `files` et `fingerprint`, et le message donne la commande à lancer ;
- `down` **supprime quand même le workspace** (route, conteneurs, volumes, réseaux, worktree), avec un avertissement
  `command_not_approved`. Ce que la commande du projet aurait nettoyé ailleurs, par exemple une base de données hors du workspace,
  peut rester. Les changements non commités sont toujours refusés sans `--force`.

`project approve` lit la définition dans l'arbre de travail du clone, ou avec `--workspace` celle du worktree du workspace. Il
affiche chaque argument des deux commandes, en entier, en ASCII (les autres caractères sous la forme `\u{...}`), les fichiers
couverts avec leur SHA-256, et une fois l'approbation donnée enregistre une empreinte par commande. Les 16 dernières approbations
de chaque commande sont gardées, pour que des branches puissent déclarer des commandes différentes. Supprimer ou déplacer un dépôt
les oublie. Arguments RPC de `project.approve` : `project`, `workspace`, `fingerprint`, ou `commands` (celles d'une
réponse de `project.review`) et `fingerprint` ; le résultat contient `commands` (avec `files`), `fingerprint` et `approved`.

**Ce que couvre une approbation.** Changer l'un de ces fichiers demande une nouvelle approbation :

- les fichiers du worktree que nomme l'argv : son programme quand c'est un chemin, un argument qui est le chemin d'un fichier
  (`sh scripts/up.sh`), y compris après un `=` (`--file=compose.yaml`) ;
- pour `up` et `down`, ce que le projet liste dans `workspace.reads` : des fichiers, et des dossiers avec tout leur contenu. Un
  fichier listé qui n'existe pas est couvert aussi : le créer redemande une approbation.

Spillway ne sait pas ce qu'un outil lit de lui-même. `make up` ou une commande compose lit des fichiers que son argv ne nomme pas, et
un script peut en appeler un autre : **listez-les**, sinon ils peuvent changer sans nouvelle approbation. `project approve` le dit
pour une commande qui ne couvre aucun fichier.

```toml
[workspace]
up = ["podman", "compose", "up", "--detach", "--build"]
reads = ["compose.yaml", "Containerfile", ".spillway/scripts"]
```

Un fichier couvert qui est un lien hors du worktree, ne peut pas être lu, ou dépasse 32 Mio (128 Mio et 1 000 fichiers pour une
commande) échoue avec `hook_failed` : la commande ne tourne jamais, et `down` supprime le workspace sans elle. Ne sont pas couverts :
le programme trouvé dans le `PATH`, un fichier hors du worktree que nomme l'argv, une image. Les fichiers sont lus juste avant le
démarrage de la commande, sans être verrouillés : un processus du même compte qui en change un à cet instant précis n'est pas vu.

Une approbation donnée avant le 2026-12-26 ne reste valable que pour une commande qui ne couvre aucun fichier. Les autres sont à
approuver de nouveau.

## Historique du CPU et de la mémoire

```bash
spillway-env metrics install
spillway-env environment history --from 2026-12-21T00:00:00Z --to 2026-12-22T00:00:00Z [--step 300]
```

`setup` installe le collecteur sur un environnement local ; ailleurs, lancez `metrics install`. Il écrit l'unité utilisateur
`~/.config/systemd/user/spillway-env-metrics.service`, l'active et la (re)démarre. Aucun droit root n'est nécessaire. L'unité lance le
binaire qui l'a installée : relancez-le si le binaire change de place. Un service utilisateur s'arrête à la fin de la dernière session
du compte : sur un serveur, activez le « lingering » pour le compte (`loginctl enable-linger`), comme pour le proxy.

Le service lance `spillway-env metrics collect` : un relevé toutes les 10 s, une ligne par minute dans
`~/.local/state/spillway/metrics/YYYY-MM-DD` (UTC, mode 600) :

```text
<minute, Unix seconds> <cpu mean %> <cpu max %> <memory mean bytes> <memory max bytes> <samples>
```

L'arrêter ou le redémarrer perd la minute en cours de relevé. Les fichiers de plus de `SPILLWAY_METRICS_RETENTION_DAYS` jours sont
retirés, en comptant depuis le précédent jour de collecte, pour qu'une horloge fausse n'efface pas l'historique. `environment check` a
la vérification `metrics`, qui échoue tant que le service n'est pas actif ; elle ne bloque rien.

`environment history` (`from`, `to` et `step` dans une requête) répond
`{"from","to","step","points":[{"time","cpu_percent_mean","cpu_percent_max",
"mem_used_bytes_mean","mem_used_bytes_max"}]}`. Un point couvre `step` secondes à partir de son `time`, le premier à `from` ; il réunit
les minutes qui commencent dans cet intervalle, avec des moyennes pondérées par leurs relevés. Un intervalle qui n'en a aucune n'a pas
de point. `step` vaut 60 au moins et par défaut. Il y a au plus 2000 points : un pas trop petit pour la période n'est pas refusé mais
relevé au plus petit nombre entier de minutes qui convient, et le `step` de la réponse est celui qui a servi.

## Runs d'un runner

```bash
spillway-env run list [--project <project>] [--limit <n>] [--json]
spillway-env run output <id> [--tail <n>] [--json]
```

Les deux ne font que lire l'état de la [file des runs](../../specs/spec-runq.md), sur un environnement qui a le rôle
`runner` (tout autre répond `invalid_request`). Son dossier est `SPILLWAY_RUNQ_HOME` dans les réglages, `~/runq` sans lui. Une file
absente ou illisible est une erreur (`not_configured` quand elle n'est pas installée), jamais une liste vide.

`run.list` (arguments `project` et `limit`, 50 par défaut et 500 au plus) donne `runs`, le dernier arrivé en premier :

| Champ | |
|---|---|
| `id`, `project` | tels que la file les connaît |
| `commit` | l'instantané qui a tourné ; `null` pour un run fait par un `runq` qui ne le notait pas |
| `task` | l'étiquette donnée par le client, peut être vide |
| `state` | `waiting`, `running`, `done` (code 0), `failed` (tout autre), `cancelled`, `timeout`, `disconnected` |
| `exit_code` | `null` tant que le run n'est pas fini ; 124 pour `timeout`, 130 pour `cancelled` et `disconnected` |
| `started_at`, `finished_at` | UTC ; `null` tant que ce n'est pas atteint |
| `source` | le nom que le runner a donné au client qui a envoyé le run. Sur un runner installé à la main, son adresse ; `local` pour un run lancé sur le runner lui-même |

Un run annulé avant d'avoir démarré ne laisse aucune trace. L'historique est lu sur ses 4 derniers Mio.

`run.output` (arguments `id`, et `tail`, 200 par défaut et 5000 au plus) donne `lines`, `truncated` (une partie antérieure de la sortie
a été laissée de côté : au-delà de `tail`, ou des 2 derniers Mio) et `expired` (le run est connu mais son journal a été écarté par la
rotation). Un run qui attend n'a pas encore de ligne. Un id que personne ne connaît est `unknown_run`. La sortie vient du code du
projet : elle n'est **pas fiable**, rendue telle quelle en JSON, à montrer comme du texte simple et jamais comme du HTML. Sans
`--json`, les caractères de contrôle sont retirés.

## Journal des tentatives

```bash
spillway-env journal export [--since YYYY-MM-DD] [--json]
```

RPC : `journal.export`, argument `since` (facultatif). Il rend les événements du [journal des tentatives](spillway-log.md) de ce compte,
pour la [revue hebdomadaire](weekly-review.md) sur le poste :

```json
{"events": [{"v": 1, "event": "start", "...": "..."}], "skipped": 0}
```

Il est en lecture seule. `skipped` compte les lignes illisibles de tout le journal. Avec `since`, une tentative est rendue entière ou
pas du tout, selon le jour où elle a commencé (UTC) ; un événement dont le début n'est pas dans ce journal, et une approbation, suivent
leur propre jour. Sans journal, la liste est vide ; un journal qui ne peut pas être lu est une `runtime_error`. Sans `--json`, les
événements sont affichés comme des lignes du journal.

## Journal des appels

Tout appel qui change quelque chose ou n'appartient qu'à l'opérateur ajoute une ligne au journal des appels quand il se termine, refus
et échecs compris. Les lectures ne sont pas notées. Une ligne `project approve` avec un `fingerprint` dans ses arguments est une
approbation ; sans, les commandes ont seulement été montrées. Ce n'est pas le [journal des tentatives](#journal-des-tentatives), et
aucune commande ne le lit ni ne le collecte.

| Appelant | Fichier |
|---|---|
| le compte de l'environnement | `~/.local/state/spillway/calls.jsonl` |
| root | `/var/lib/spillway/calls.jsonl` (jamais dans le dossier personnel d'un autre compte) |

```json
{"v":1,"at":"2026-12-23T10:15:30.007Z","actor":"operator","command":"workspace.down",
 "target":"demo-site-fix-login","args":{"slug":"demo-site-fix-login","force":true},
 "code":"session_mismatch","duration_ms":41}
```

| Champ | Contenu |
|---|---|
| `v` | 1 |
| `at` | quand l'appel a commencé, UTC |
| `actor` | l'acteur déclaré |
| `command` | comme dans la forme RPC ; aussi `setup`, `install`, `self-update`, `metrics.install` |
| `target` | le slug du workspace ou le projet, sinon le chemin ou l'hôte de la route ; peut être `null` |
| `args` | seulement les arguments ci-dessous |
| `code` | `ok`, ou le code d'erreur |
| `duration_ms` | |

| Commande | Arguments gardés |
|---|---|
| `workspace.up` | `repo`, `branch`, `base` |
| `workspace.down` | `slug`, `force` |
| `worktree.remove` | `path`, `force` |
| `route.remove` | `address`, l'hôte seulement |
| `repo.prepare` | `rotate` (le projet de l'URL est le `target` ; l'URL n'est jamais gardée) |
| `repo.clone`, `identity.setup` | aucun |
| `repo.remove` / `repo.move` | `project`, `force` / `project`, `group` |
| `group.set`, `group.sync` | `name` |
| `project.approve` | `project`, `workspace` |
| `trust.add`, `trust.remove` | `repository` |
| `environment.request-*` | `max_workspaces`, `max_runs`, `version`, `roles`, `runner` |
| `setup` / `install` | `name`, `port`, `runner` / `version`, `roles` |
| `metrics.install`, `self-update` | aucun ; un `self-update` qui n'a rien à faire n'est pas noté |

Une valeur qui n'est pas un nom ou un chemin court et simple est gardée comme `[invalid]`, une valeur qui ressemble à un identifiant
secret comme `[redacted]` : un filet de sécurité, pas une garantie.

Le fichier est en mode 600. À 10 Mio, il devient `calls.jsonl.1`, à la place du précédent. `calls.jsonl.lock`, à côté, met les écritures
en file. Un lien, ou tout ce qui n'est pas un fichier ordinaire dans un dossier du compte qui écrit, est refusé. Un journal qui ne peut
pas être écrit donne un avertissement sur stderr et ne change jamais le résultat. Ne sont pas notés : une requête illisible ou qui ne
nomme aucune commande connue, un appel `rpc` fait en root (sa requête n'est pas lue), et un appel tué. Le compte des agents peut
réécrire son propre journal : il aide à comprendre ce qui s'est passé, il ne prouve rien.

## Demandes et service de mise à jour

Sur un environnement distant, les réglages et les binaires appartiennent à root. Le compte des agents peut seulement déposer une
demande, que le service root `spillway-env-update` vérifie de nouveau et applique :

```bash
spillway-env environment request-limit --max-workspaces 3     # or --max-runs
spillway-env environment request-update 1.2.3
spillway-env environment request-roles dev,runner
spillway-env environment request-runner --none                # or a name
```

Arguments RPC : `max_workspaces` ou `max_runs`, `version`, `roles`, `runner` (ou `null`). La réponse est
`{"request":{"kind","value","state":"pending"}}`, avec les `limits` actuelles pour `request-limit`. Une nouvelle demande remplace celle
du même genre. `environment info` donne `update` : `{"version","state","message"}` de la dernière mise à jour demandée ou faite par le
service, où `state` est `pending`, `waiting`, `done`, `refused` ou `failed` ; sinon `null`. L'issue des autres demandes est dans
`/var/lib/spillway/status/` et dans le journal du service (`journalctl -u spillway-env-update`).

Refus, avec leur raison :

- une limite au-dessus de son plafond (`limit_above_ceiling`), moins de workspaces qu'il n'en existe, aucun run permis alors que des
  runs attendent ;
- une version qui n'est pas plus récente, ou une pré-version (`update_refused`) ;
- les rôles : plus aucun, `sensei`, retirer `dev` alors que des workspaces existent, retirer `runner` alors que sa file n'est pas vide
  ou ne peut pas être lue, ou qu'un fichier de clés du compte des runs ou des agents (`/etc/ssh/authorized_keys/<account>`, géré par root, ou `~/.ssh/authorized_keys`)
  contient une clé `runq-gate` (un environnement `dev` est rattaché) ;
- un runner : un environnement ne peut pas vérifier le rôle d'un autre, donc seuls `null`, le runner déjà rattaché, ou lui-même (avec le
  rôle `runner`) sont acceptés. Pour en rattacher un autre, root lance `runq-client-setup.sh` pour la clé et modifie `SPILLWAY_RUNNER`.

Ajouter le rôle `runner` ne fait que le déclarer : `environment check` échoue à sa vérification `queue` tant que root n'a pas lancé
[`bootstrap.sh`](../../scripts/vps-dev-setup/README.md#run-queue-install-a-runner), qui crée le compte des runs et la file.

Ajouter le rôle `orchestrator` installe `spillway-orchestrator` à la version en place ; le retirer supprime le binaire.

### Le service

Le `setup` de root installe `spillway-env-update.service`, `.path` (une demande est arrivée) et `.timer` (toutes les 5 minutes), quand
`/usr/local/bin/spillway-env` et le compte des agents (`--agent-user`, `spillway-agent` par défaut) existent. Le service lance
`spillway-env self-update` en root.

Il n'installe **rien** tant que root n'a pas mis la clé publique [minisign](https://jedisct1.github.io/minisign/) des releases dans
`/etc/spillway/release.pub`. Une release doit alors porter `checksums.txt.minisig`, une signature de `checksums.txt` dont le commentaire
de confiance contient `v<version>`. L'opérateur la signe avant de la publier : voir [releases](releases.md). Le même fichier fait
vérifier cette signature par [`install`](install.md#la-signature-de-la-release).

- La signature est vérifiée, puis la somme de contrôle de chaque binaire. Seuls les binaires déjà dans `/usr/local/bin` sont mis à jour,
  jamais vers une version antérieure. Les releases existent pour Linux x86_64 et ARM64.
- Il ne bascule que si aucun agent ne tourne et qu'aucune commande de workspace n'est en cours. Un agent est un processus du compte des
  agents nommé `claude`, `codex`, `gemini`, `vibe`, `aider` ou `opencode`, ou dont `SPILLWAY_MODEL` vaut un modèle.
- Chaque nouveau binaire doit répondre avec sa version avant et après la bascule, sinon tous reviennent. Les fichiers précédents restent
  sous le nom `<name>.previous`.
- Une fois par jour, `SPILLWAY_AUTO_UPDATE` décide de ce qu'il prend de lui-même : `patch` (défaut) la plus récente de la même version
  mineure, `minor` de la même majeure, `off` rien. Une release qui a échoué n'est pas réessayée d'elle-même.

## Clé d'un orchestrateur distant

`spillway-env gate orchestrator <project>...` est la commande forcée de la clé SSH d'un
[orchestrateur distant](orchestrator.md#un-orchestrateur-distant). Elle lit la ligne de commande demandée par le client
(`SSH_ORIGINAL_COMMAND`) et ne la lance jamais : seuls `spillway-env version` et `spillway-env rpc`, exactement,
reçoivent une réponse. Une requête `rpc` doit avoir l'acteur `orchestrator` et l'une des commandes qu'utilise le
planificateur : workspaces, sessions, tests et règles, jamais une approbation, un dépôt, un rôle ou une limite. Elle
doit aussi porter sur l'un des projets nommés : `<project>`, si un seul projet a ce nom ici, ou `<group>/<project>`.
`repo.list` et `workspace.list` omettent les autres. Sans projet, la ligne n'ouvre rien. Tout le reste est
`not_permitted`. Les autres clés du compte ne sont pas concernées.

## Forme RPC

`spillway-env rpc` lit une requête JSON sur stdin (64 Kio au plus, 512 Kio pour `agent.start`), jusqu'à sa fin. En SSH, la ligne de
commande distante est une constante : rien n'a donc besoin de guillemets :

```bash
echo '{"contract":1,"command":"environment.info","actor":"operator","args":{}}' \
  | ssh dev-server-1 spillway-env rpc
```

| Champ | | |
|---|---|---|
| `contract` | obligatoire | entier, le contrat de l'appelant |
| `command` | obligatoire | `<group>.<verb>`, ou `version` |
| `actor` | facultatif | comme ci-dessus ; `unknown` s'il est absent |
| `args` | facultatif | objet ; un argument que la commande ne connaît pas est refusé |

La dernière ligne de stdout est le résultat :

```json
{"ok":true,"contract":1,"data":{}}
{"ok":false,"contract":1,"error":{"code":"not_configured","message":"...","details":{}}}
```

| Code de sortie | Sens |
|---|---|
| 0 | succès |
| 1 | échec, décrit par `error` |
| 2 | requête ou usage invalide |
| 3 | contrat incompatible (`details.contract_min`, `details.contract_max`) |

255 est laissé à SSH : traitez-le, ainsi qu'un délai dépassé ou une dernière ligne qui n'est pas un résultat, comme « environnement
injoignable ».

`spillway-env version` n'a besoin d'aucune configuration et affiche une ligne dont les quatre champs ne changent jamais (`name`,
`version`, `contract_min`, `contract_max`), avec ou sans `--json`. Appelez-le en premier.

## Réglages

Des lignes `KEY=VALUE`, lues comme des données et jamais exécutées. Un environnement distant a `/etc/spillway/environment.conf` (root,
644) ; il l'emporte dès qu'il existe. Sinon l'environnement est local et lit `~/.config/spillway/environment.conf`. Les variables de
l'appelant ne les remplacent pas.

| Clé | Défaut | Sert à |
|---|---|---|
| `SPILLWAY_ENV_NAME` | aucun, obligatoire | nom de l'environnement |
| `SPILLWAY_DEV_DOMAIN` | obligatoire à distance ; en local, `localhost` | URL des workspaces |
| `SPILLWAY_OPERATOR` | aucun | identité Git |
| `SPILLWAY_OPERATOR_USER` | `spillway-operator` | compte Unix de l'opérateur : ni agent ni commande de projet n'y tourne, et les [approbations](#approbation-des-commandes-du-projet) sont les siennes |
| `SPILLWAY_MAX_WORKSPACES`, `..._CEILING` | 4, 4 | limite de workspaces |
| `SPILLWAY_MAX_RUNS`, `..._CEILING` | 1, 4 | runs en parallèle (rôle `runner`) |
| `SPILLWAY_AUTO_UPDATE` | `patch` | `off`, `patch` ou `minor` |
| `SPILLWAY_ROLES` | non déclaré | `dev`, `runner`, `orchestrator`, `sensei`, séparés par des virgules |
| `SPILLWAY_RUNNER_USER` | aucun | compte des runs (rôle `runner`), écrit par `bootstrap.sh` |
| `SPILLWAY_RUNQ_HOME` | `~/runq` | dossier de la file des runs (rôle `runner`), écrit par `bootstrap.sh` |
| `SPILLWAY_HOOK_TIMEOUT_SECONDS` | 300 | délai d'une commande de projet qui n'en demande pas, 1 à 86400 |
| `SPILLWAY_HOOK_TIMEOUT_MAX_SECONDS` | 1800 | le plus qu'obtient une commande de projet, 1 à 86400 |
| `SPILLWAY_RUNNER` | aucun | runner auquel un environnement `dev` confie ses runs |
| `SPILLWAY_ROOT` | `~/spillway` | dossier des projets |
| `SPILLWAY_EDGE_NETWORK` | `edge` | réseau partagé avec le proxy |
| `SPILLWAY_PROXY_PORT` | 8880 | en local seulement : port du proxy, dans les URL |
| `SPILLWAY_TRUSTED_REPOS` | aucun | dépôts dont les agents peuvent tourner en mode `standard`, sous la forme `github.com/owner/repo`, séparés par des virgules. Sur un environnement distant, lu seulement tant que le compte opérateur ne [tient pas la liste](#dépôts-fiables) |
| `SPILLWAY_AGENT_CONTAINER_CPUS`, `..._MEMORY`, `..._PIDS` | 2, `4g`, 512 | limites du conteneur ou du sandbox d'un agent isolé |
| `SPILLWAY_WORKSPACE_CPUS`, `SPILLWAY_WORKSPACE_MEMORY` | 2, `2g` | plafond de tous les conteneurs d'un atelier isolé, ensemble |
| `SPILLWAY_GATEWAY_IMAGE` | une image `distroless/cc` | image de la passerelle des agents isolés, épinglée par empreinte ; le message d'`agent start` nomme celle par défaut |
| `SPILLWAY_METRICS_RETENTION_DAYS` | 30 | jours d'historique du CPU et de la mémoire, 1 à 365 |

Les noms utilisés avant le préfixe `SPILLWAY_` (`ENV_NAME`, `MAX_WORKSPACES`...) sont toujours lus, avec un avertissement sur stderr ; le
nouveau nom l'emporte.

`setup` écrit `SPILLWAY_ROLES` quand il manque (`sensei,dev` sur un environnement local, `dev` sur un environnement distant) et
`SPILLWAY_RUNNER` avec `--runner <name>` ; il ne remplace jamais ni l'un ni l'autre. Sur un environnement distant, il est lancé par root,
sur un fichier que root a déjà créé, et installe aussi le [service de mise à jour](#demandes-et-service-de-mise-à-jour) et
le dossier des [approbations](#approbation-des-commandes-du-projet) de l'opérateur :

```bash
spillway-env setup --runner runner-1     # as root; --runner and --agent-user are optional
```

Tant qu'aucun rôle n'est déclaré, `environment info` répond `roles: null` et `environment check` lance les vérifications `proxy` et
`isolation`. La vérification `queue` se lance là où le rôle `runner` est déclaré.
<!-- translates: 9c3b19671579494f366f46e562256a8d35f12c2b -->
