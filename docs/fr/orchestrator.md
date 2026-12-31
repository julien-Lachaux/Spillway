# spillway-orchestrator

[English](../en/orchestrator.md)

Répartit le travail entre les agents des projets. Spécification :
[spec-orchestrator.md](../../specs/spec-orchestrator.md). Le choix d'un modèle est décrit dans
[model-routing.md](model-routing.md).

**Fait à ce jour :** les tâches sont créées, travaillées par une session d'agent, relues, puis attendent leur
publication. Le poste les publie (plus bas).

## Commandes

| Commande | Ce qu'elle fait |
| --- | --- |
| `serve` | Tourne jusqu'à son arrêt. Le seul processus qui écrit l'état. Refuse de tourner en root. |
| `serve --attached` | Pareil, jusqu'à la fermeture de son entrée standard : l'application de bureau le démarre ainsi, pour qu'il s'arrête avec elle. |
| `service install\|remove\|status` | `serve` comme service utilisateur systemd. |
| `rpc` | Lit une requête JSON sur stdin, écrit une ligne de résultat JSON. |
| `version` | Nom, version et contrats, sur une ligne de JSON. |
| `routing pick` | Choisit le modèle d'une tâche. |

`spillway-orchestrator service install` fait tourner `serve` comme service utilisateur systemd (sans root), qui démarre
avec la session et redémarre après un échec ; `service remove` et `service status`. Sur un serveur,
`loginctl enable-linger` le garde en marche sans session ouverte. Sur le poste, démarrez-le plutôt depuis
l'[application](desktop.md) : il ne travaille alors jamais sans personne devant.

## Requêtes

L'enveloppe, `contract` et les codes de sortie sont ceux de `spillway-env rpc` :

```bash
echo '{"contract":1,"command":"status","actor":"operator"}' | spillway-orchestrator rpc
```

| Commande | Arguments | A besoin de `serve` |
| --- | --- | --- |
| `version`, `status` | aucun | Non |
| `task.list` | `project?`, `state?`, `full?` (tâches entières, les 50 dernières entrées du journal) | Non |
| `task.show`, `task.log` | `task` | Non |
| `configuration.import` (opérateur) | `matrix` (le texte de `routing.toml`), `environments[]?` (`name`, `address`, `fingerprint`, `host_key`), `shared_agents?` | Oui |
| `project.assign` (opérateur) | `project`, `environments[]`, `max_attempts?` (1 à 100, 6 par défaut), `session_timeout_seconds?` (60 à 86400, 7200 par défaut) | Oui |
| `task.approve` (opérateur) | `task`, `level`, `by`, `reason?` ; et `repo` [sur un environnement distant](#approuver-le-niveau-le-plus-haut) | Oui |
| `task.lower-level` (opérateur) | `task`, `level` | Oui |
| `task.stop`, `task.retry` | `task` | Oui |
| `task.review` (opérateur) | `task` | Oui |
| `task.publication` (opérateur) | `task`, `number`, `title` | Oui |
| `task.pull-request` (opérateur) | `task`, `state` (`open`, `merged`, `closed`), `done?` (avec `closed` : la tâche est faite) | Oui |
| `task.link` (opérateur) | `task`, `card` (`id`, `title`, `list`) | Oui |
| `project.stop` (opérateur) | `project`, `stop_tasks?` | Oui |
| `project.start` (opérateur) | `project` | Oui |
| `project.export`, `project.release` (opérateur) | `project` | Oui |
| `project.import` (opérateur) | `project`, `tasks[]`, `rules?` (accepté des anciens clients, n'active rien) | Oui |
| `rule.list` | `project?` | Non |
| `rule.runs` | `project?`, `rule?` | Non |
| `rule.enable` (opérateur) | `project`, `rule`, `environment`, `enabled` | Oui |
| `provider.list` | `test?`, `provider?` | Non |
| `event.list` | `after?` | Non |
| `task.create` | `project`, `title`, `type`, `instructions`, `level`, `agent`, `language?`, `environment?`, `card?` (`id`, `title`, `list`) | Oui |

`task.create` a besoin de la matrice (`routing.toml`) de cette machine, pour vérifier le niveau. `type` et `agent`
prennent les valeurs du journal. Un agent que le projet désactive fait échouer la tâche (`agent_inactive`) au moment où
il démarrerait.

## Commandes du client

Depuis le poste, pour l'opérateur :

```bash
spillway orchestrator assign <project> <env>... [--orchestrator <env>] \
    [--max-attempts <n>] [--session-timeout <seconds>]
spillway orchestrator stop <project> [--stop-tasks] [--orchestrator <env>]
spillway orchestrator start <project> [--orchestrator <env>]
spillway orchestrator configure <orchestrator> [<env>...] [--projects <a,b>] [--shared-agents]
spillway orchestrator status [--orchestrator <env>] [--json]
spillway task link <task-id> --card <id> --title <title> --list <list> [--orchestrator <env>]
spillway task done <task-id> [--orchestrator <env>]
```

- `assign` confie le projet à l'orchestrateur de `--orchestrator` (`local` par défaut) ; ses tâches tournent sur les
  environnements listés, dans cet ordre. Chacun doit être connu (`spillway env ls`), et une cible distante dont les
  rôles sont connus doit avoir le rôle `orchestrator`. Tous les autres environnements connus sont d'abord interrogés :
  si l'un gère déjà le projet, ou ne peut pas être vérifié, rien n'est attribué. Un environnement injoignable n'est
  laissé de côté que si ses rôles, tels que lus en dernier, n'incluent pas `orchestrator`. Pour changer
  d'orchestrateur, utilisez `spillway task move`.
- `stop` arrête le travail sur un projet ; les autres continuent. Ses tâches en attente ne sont plus distribuées et ses
  règles ne démarrent rien. Si des tâches sont en cours (une session, ses tests ou un relecteur), la commande est
  refusée, sauf avec `--stop-tasks` : elles sont arrêtées et se remettent en attente, et la tentative interrompue
  compte. Le projet reste attribué, et `start` le reprend. Un push fait entre-temps est vu à ce moment-là, comme après
  un arrêt de `serve`.
- `configure` prépare un [orchestrateur distant](#un-orchestrateur-distant).
- `status` liste, pour chaque environnement connu, les projets que gère son orchestrateur, leurs environnements et
  depuis quand. Il ne change rien. Un environnement qui ne peut pas être interrogé est listé `unreachable` (ou
  `incompatible`, `error`) et la commande réussit, sauf si c'est celui nommé avec `--orchestrator`. Celui qui ne répond
  pas et dont les rôles, tels que lus en dernier, n'incluent pas `orchestrator` est omis, comme l'est un poste sans
  `spillway-orchestrator`.
- `link` enregistre la carte d'une tâche, avec l'identifiant, le titre et la liste donnés : le client ne lit aucun
  tableau de cartes.
- `done` est décrit dans [Publication](#publication).

## Environnements

Les environnements d'un projet sont joints par leur nom : `local` lance `spillway-env` sur cette machine, tout autre nom
est lu dans `environments.toml`, à côté de la matrice, avec sa clé d'hôte confirmée (le fichier qu'écrit
`spillway env add`). Un orchestrateur refuse un projet dont il ne connaît pas les environnements (`not_configured`).

Un projet porte le même nom que dans la matrice ; il correspond au dépôt `[<group>/]<project>` d'un environnement par sa
dernière partie.

### Un orchestrateur distant

`serve` y tourne comme sur le poste, avec sa propre configuration, envoyée par :

```bash
spillway orchestrator configure orch-server-1 dev-server-1 dev-server-2 --projects demo-site
```

- La commande concerne les projets que cet orchestrateur gère maintenant et ceux de `--projects`.
- Elle copie la matrice, sans vos autres projets et sans ses commentaires, et les environnements nommés, avec les clés
  d'hôte que vous avez confirmées. Rien d'autre : aucun accès à GitHub, aucun autre projet ni environnement, aucune de
  vos clés. `local` est refusé : là-bas, ce serait l'autre machine.
- Relancez-la après chaque changement de la matrice. Sans environnement, ceux qu'il a sont gardés ; avec au moins un,
  ils remplacent la liste. Un environnement où travaille un projet de cet orchestrateur ne peut pas être retiré.
- Une machine qui a aussi le rôle `dev` est refusée : ses agents pourraient lire la clé et s'en servir sur tous les
  environnements qui l'autorisent. Préférez une machine sans agents ; `--shared-agents` accepte le risque.
- Avant d'y déplacer un autre projet, relancez la commande avec ce projet et changez le fichier ci-dessous : d'ici là,
  les environnements refusent ce qui est demandé pour lui, et ses tâches attendent.
- Elle ne remplace jamais une matrice ou une liste écrite sur cette machine à la main ou par `spillway env`.
- L'orchestrateur fabrique sa propre clé SSH, `orchestrator_key`, à côté de sa matrice. La partie privée ne quitte
  jamais la machine, et `configure` affiche la partie publique. Pour changer de clé, supprimez ce fichier là-bas,
  relancez `configure`, puis changez son fichier sur chaque environnement.

`configure` affiche la clé publique et les projets auxquels elle sert. En root, sur chaque environnement nommé,
écrivez-les dans `/etc/spillway/orchestrator-clients/<orchestrateur>.pub` :

```text
# projects: demo-site
ssh-ed25519 AAAA...
```

puis lancez `bootstrap.sh keys`. Le script écrit la ligne restreinte pour le compte des agents et laisse les autres clés
telles quelles : la clé n'ouvre aucun shell et ne redirige rien, voir
[le filtre](spillway-env.md#clé-dun-orchestrateur-distant). Ne collez jamais la clé elle-même dans un fichier
`authorized_keys` : seule, elle ouvre un shell.

- `# from: 100.64.0.10`, avant la clé, restreint les adresses d'où elle peut venir (par défaut : le tailnet).
- Si un projet est dans un groupe, écrivez `<group>/<project>`. Un nom court désigne le seul projet de ce nom sur
  l'environnement, ou celui qui est hors d'un groupe : si celui-là est supprimé, la même ligne désignerait son homonyme
  dans un groupe.
- Pour révoquer la clé, supprimez le fichier et relancez `bootstrap.sh keys`. Si cela se termine par une erreur, la clé
  donne toujours accès.

La clé peut quand même démarrer des agents et lancer des commandes approuvées pour ses projets : révoquez-la dès que
vous avez un doute sur la machine de l'orchestrateur. Les projets limitent ce que la clé peut demander, pas ce qu'un
agent qu'elle démarre peut atteindre : tant que les agents ne sont pas isolés, ceux d'un environnement partagent un même
compte.

## Ce que fait `serve`

**Pas encore sans surveillance** (décision de l'opérateur, 2026-12-26) : l'étape 1 de la
[spec](../../specs/spec-hostile-agent.md#order) vient d'abord. Restez présent pendant que `serve` fait tourner
des tâches.

Toutes les 5 secondes, la tâche la plus ancienne d'abord :

- **Une tâche en attente** prend le premier environnement de son projet qui répond, a le rôle `dev`, porte le dépôt, a
  une place libre et un fournisseur configuré pour un modèle qui peut être choisi. Puis `workspace.up` sur la branche
  `task/<day>-<id>`, un `start` dans le journal, et `agent.start`. Une tâche garde son environnement une fois que son
  travail y est.
- **Une tâche en cours** est lue avec `agent.show`. Une session disparue est une tentative en échec (`interrupted`).
  Passé le délai, elle est arrêtée.
- **Une session qui dit `done`** est suivie des tests du projet (`workspace.tests-start`, `tests-show`), si sa branche de
  base en déclare. Ils doivent passer : un run rouge est un échec, et le `fixer` reçoit la fin de la sortie. Un runner
  injoignable, une commande, une image ou une approbation manquante, ou des fichiers non commités font attendre la tâche (`runner`,
  `operator`) ; elle ne passe jamais à la suite.
- **Une tentative terminée** est inscrite au journal (`finish`). Un travail réussi passe en `review` ; tout le reste fait
  une nouvelle tentative, jusqu'à `max_attempts` depuis le dernier `task.retry`. Après un quota ou une erreur du
  fournisseur, le modèle est mis de côté une heure.

- **Un travail fini est relu** par `review-code` puis `review-security`, chacun dans une session du même workspace, avec
  un autre modèle que celui de l'auteur. Le verdict est la dernière ligne du relecteur, avec un code choisi pour ce tour.
  `changes` ou `rejected` est un échec : un `fixer` reçoit les remarques. Des tests rouges, une revue refusée et `gave-up`
  sont des échecs, et deux échecs font monter la tâche d'un niveau (`max_failures` de la matrice). Une session sans
  verdict, ou une branche qui a changé entre-temps, n'est pas un échec : elle est refaite, et après trois de suite
  seulement toutes les 5 minutes.
- **Un travail accepté est relancé** avec `workspace.up`, pour que le workspace le montre même si l'application ne
  lit ses fichiers qu'à son démarrage. La commande du projet doit
  [remplacer ce qui tourne déjà](spillway-env.md#workspaces). Jusque-là, son URL peut montrer un état antérieur. Si le démarrage est refusé
  ou échoue (par exemple, l'agent a modifié la commande `workspace.up`, qui demande alors votre approbation), le
  journal de la tâche et le workspace disent pourquoi, et la tâche attend quand même sa publication : réglez la
  cause, puis relancez le workspace.

| Attend | Sens |
| --- | --- |
| `approval` | le niveau le plus haut : [`task.approve`](#approuver-le-niveau-le-plus-haut), ou `task.lower-level` |
| `no_environment`, `limit`, `no_model` | regardé de nouveau après 30 secondes |
| `operator` | quelque chose a été refusé (voir le journal de la tâche), réessayé après 5 minutes |
| `environment_unreachable` | tourne toujours là-bas ; jamais relancée ailleurs |
| `reviewer` | une revue est due ou en cours |
| `publication` | acceptée : à pousser par le poste |

Un environnement qui a à la fois les rôles `orchestrator` et `dev` ne lance, sans `task.approve`, aucun niveau le plus
haut accordé par défaut à un projet ou à un rôle : ses agents peuvent lire ce que détient l'orchestrateur. Quand la
machine de l'orchestrateur a les deux, `serve` le dit au démarrage et `status` le liste dans `warnings`.

Là où [l'isolation est exigée](spillway-env.md#agents), un environnement ne prend aucune tâche d'un projet en
`standard`. Si aucun autre environnement du projet ne la prend, la tâche attend avec `operator`, son journal dit quoi
faire, et aucune tentative n'est perdue. Une revue due attend aussi.

La définition de la branche de base (`project.definition`) dit quels agents et quels relecteurs sont actifs, et le
langage d'une tâche qui n'en nomme aucun.

La même réponse donne la version de Spillway qu'épingle la branche de base dans `.spillway/lock.toml`. Un projet sans ce
fichier n'épingle rien. Sinon, la version doit être exactement celle de l'orchestrateur : tant qu'elle ne l'est pas, les
tâches du projet attendent avec `operator` et leur journal dit quelle version installer. Elles attendent aussi quand le
fichier ne peut pas être lu, ou quand le `spillway-env` de l'environnement est trop ancien pour le donner. Aucun autre
environnement n'est alors essayé : l'épinglage est celui du projet, donc mettez à jour un clone en retard. Une revue due
attend aussi.

Les requêtes qui changent quelque chose sont traitées une à la fois, et `task.stop` appelle l'environnement. Un seul
`workspace.up` à la fois : s'il est long, il retarde les autres tâches.

## Approuver le niveau le plus haut

Une approbation vaut pour une tâche d'un dépôt, et sert à toutes les tentatives suivantes de cette tâche.

**Sur un environnement distant, seul le compte opérateur approuve** : envoyez la requête à la machine de l'orchestrateur
sous ce compte, avec le dépôt de la tâche (`owner/repo`). Le compte des agents reçoit `not_permitted`.

```bash
echo '{"contract":1,"command":"task.approve","actor":"operator","args":{"task":"<task-id>",
  "repo":"acme/demo-site","level":5,"by":"operator"}}' | ssh dev-operator spillway-orchestrator rpc
```

- L'approbation est dans `/var/lib/spillway/operator/levels.json`, admis aux mêmes conditions que les
  [approbations de commandes](spillway-env.md#approbation-des-commandes-du-projet). S'il ne peut pas l'être, rien n'est
  approuvé et le journal de la tâche dit pourquoi. `serve` la recopie dans le journal des tentatives quand une tentative
  s'en sert ; celle qui n'est que dans ce journal, ou enregistrée avec `spillway-log approve`, n'y compte pas.
- Le compte opérateur ne peut pas lire les tâches, donc ni la tâche, ni le dépôt, ni le niveau ne sont vérifiés, et la
  réponse le dit (`note`). `serve` regarde de nouveau en moins d'une minute : une tâche qui attend encore n'est pas celle
  qui a été approuvée.
- La dernière approbation d'une tâche remplace la précédente. Les 300 plus récentes sont gardées.
- Les tâches approuvées avant cette version sont à approuver de nouveau.

Sur un environnement local il n'y a qu'un compte et l'acteur est déclaré : l'approbation est dans le journal des
tentatives, et `repo` ne se donne pas.

## Règles

Un projet peut définir des réactions dans [`.spillway/rules.toml`](spillway-project.md#règles) : sur un push, une pull
request ouverte ou une heure du jour, lancer un agent ou un run. `serve` les lit sur la branche de base du projet. Une
règle ne démarre rien tant que l'opérateur ne l'a pas activée, par environnement :

```bash
echo '{"contract":1,"command":"rule.enable","actor":"operator","args":{"project":"demo-site",
  "rule":"security","environment":"dev-server-1","enabled":true}}' | spillway-orchestrator rpc
```

**Sur un environnement distant, seul le compte opérateur active une règle** : envoyez la requête à la machine de
l'orchestrateur sous ce compte (`... | ssh dev-operator spillway-orchestrator rpc`). Le compte des agents reçoit
`not_permitted`, et ce qu'il écrit dans l'état de l'orchestrateur n'active rien.

- Le choix est dans `/var/lib/spillway/operator/rules.json`, admis aux mêmes conditions que les
  [approbations](spillway-env.md#approbation-des-commandes-du-projet). S'il ne peut pas l'être, aucune règle n'est activée
  et `rule.list` dit pourquoi (`switches_error`).
- Désactiver une règle marche toujours, depuis les deux comptes, et abandonne les passages en attente. Depuis le compte
  des agents, cela tient jusqu'à ce que le compte opérateur active de nouveau la règle, mais cette trace est celle du
  compte des agents : pour en être sûr, désactivez-la aussi sous le compte opérateur.
- Le compte opérateur ne peut pas lire l'état de l'orchestrateur, donc ni les noms ni la présence
  d'un runner ne sont vérifiés, et la réponse le dit (`note`) : regardez ensuite `rule.list`, sous le compte des agents. `serve` voit le changement en moins d'une minute.
- `serve` refuse de tourner sous le compte opérateur.
- Les règles activées avant cette version sont désactivées : activez-les de nouveau.

Sur un environnement local il n'y a qu'un compte et l'acteur est déclaré : n'y activez aucune règle pendant que des agents
tournent sans que personne ne regarde.

- Une règle qui lance un agent s'active sur un environnement `dev` du projet, une règle qui lance un run sur un runner
  qu'utilise un tel environnement. La commande d'un run doit d'abord être approuvée sur l'environnement qui utilise le
  runner (`spillway-env project approve`).
- `serve` interroge la forge chaque minute, par la clé de déploiement d'un environnement : il n'y a ni webhook ni jeton.
  Ce qui était là avant l'activation d'une règle ne démarre rien ; le premier passage qui suit ne fait qu'en prendre note.
- Sur un poste, les règles ne démarrent que s'il est allumé. Une heure prévue manquée de plus de 10 minutes est listée
  `skipped`, pas rattrapée.
- Une pull request venue d'un fork est ignorée.
- Les agents qui ne font que rendre compte (`project-lead`, `review-*`) finissent en `done` avec leur rapport dans
  `task.show` (`report`). Le travail d'un autre agent attend sa [publication](#publication).
- `rule.list` donne chaque règle, où elle est activée et son dernier passage, ou pourquoi les règles ne peuvent pas être
  lues ; `rule.runs` ses derniers passages (sans `rule`,
  ceux de toutes les règles), avec un `reason` pour chacun de ceux qui ont échoué ou ont été ignorés.

## Publication

Seul le poste pousse. Pour une tâche qui attend en `publication`, utilisez sa page dans l'application, ou :

```bash
spillway task publish <task-id> [--title <title>] [--clone <your clone>] [--orchestrator <env>]
spillway task review <task-id> [--orchestrator <env>]
spillway task sync <task-id> [--orchestrator <env>]
spillway task done <task-id> [--orchestrator <env>]
```

`publish` a quatre étapes et s'arrête à la première qui échoue :

1. Il récupère la branche depuis l'environnement de la tâche, dans un dépôt temporaire qu'il supprime à la
   fin.
2. Il vérifie que la branche est toujours au commit qu'ont accepté les relecteurs.
3. Il lance `spillway-project check` sur ce commit, si le projet est géré par Spillway, puis pousse ce seul
   commit, avec votre propre accès Git.
4. Il ouvre la pull request, avec le titre de la tâche ou celui de `--title`, et la signale avec
   `task.publication`.

Le contrôle tourne à la version de Spillway qu'épingle le projet. Si ce poste ne l'a pas, `publish` l'installe
d'abord, depuis les releases de Spillway seulement, d'après la somme de contrôle du verrou et la
[signature de la release](spillway-project.md#signature). Quand il n'y arrive pas, rien n'est envoyé et le travail n'a pas besoin
d'une autre relecture : réglez la cause, puis publiez de nouveau. Sans clé de publication sur ce poste, la
signature n'est pas vérifiée : le récapitulatif de l'application et la commande le disent, et la publication
continue.

La branche n'est jamais extraite, donc rien de son code ne tourne sur le poste. Le hook `pre-push` du projet ne
tourne pas non plus : sa CI contrôle la pull request. Pour lancer ce hook, donnez votre propre clone avec
`--clone` : la branche passe alors par lui.

Si la branche a changé depuis la relecture, ou si le contrôle la refuse, rien n'est envoyé. `task review` relance
les tests et les deux relectures sur ce que contient la branche maintenant, dans la même tentative. Il est
refusé dès que la tâche a une pull request.

`sync` demande à GitHub ce qu'est devenue la pull request et le signale avec `task.pull-request`. L'application le
fait quand vous ouvrez la page de la tâche, et toutes les 10 minutes pour les pull requests ouvertes tant
qu'elle tourne, fenêtre fermée ou non.

- **Fusionnée** : la tâche est `done` et `serve` supprime son workspace avec `workspace.down` sans `force`. Un
  worktree avec des changements reste, et le journal de la tâche le dit.
- **Fermée sans fusion** : la tâche reste en revue. Arrêtez-la, laissez-la, rouvrez la pull request sur GitHub, ou
  fermez la tâche comme faite avec `task done`.

`done` demande d'abord à GitHub : il refuse une pull request encore ouverte, et signale `merged` si elle est
fusionnée. Une tâche sans pull request ne peut pas être fermée comme faite. Comme pour une fusion, `serve`
supprime ensuite le workspace, sans `force`.

## Déplacer un projet, fournisseurs, événements

`spillway task move <project> --from <env> --to <env>` exporte le projet (ses sessions sont arrêtées et leurs tâches
remises en attente), importe ses tâches une à une sur le nouvel orchestrateur, l'y attribue et libère l'ancien. Un échec
avant la libération le rend à l'ancien. Un projet qui travaille sur `local` ne se déplace pas, car `local` est une autre
machine pour le nouvel orchestrateur, et celui-ci doit connaître ses environnements (`configure`). Les approbations
restent sur l'ancienne machine : une tâche du niveau le plus haut a de nouveau besoin de `task.approve`.
Ses règles sont désactivées sur le nouveau, quoi que dise l'ancien : `task move` liste celles à activer de nouveau. Les
événements du journal restent là où ils ont été écrits.

`provider.list` interroge chaque environnement de développement des projets gérés (`test: true` lance les commandes
d'essai des fournisseurs, `provider` seulement celle de ce fournisseur). `event.list` donne au plus 1000 événements après le numéro `after` : `task.done`,
`task.failed`, `task.review_waiting` (une tâche attend maintenant sa publication) et `environment.unreachable`. Ils sont
gardés dans `events.jsonl`, dans le dossier d'état, sans limite : une fois qu'il y en a 10 000, la moitié la plus ancienne passe dans `events.old.jsonl`, que `event.list` ne lit pas.

## État

`spillway/orchestrator/` sous `$XDG_STATE_HOME` ou `~/.local/state` : dossiers en mode 700, fichiers en mode 600, un
fichier JSON par tâche. Les consignes peuvent contenir du code privé : le dossier reste sur la machine. Une tâche `done`
ou `failed` est retirée 90 jours après sa dernière entrée de journal ; une tâche `done` dont le workspace reste à
supprimer est gardée. Au démarrage, `serve` reprend d'après les fichiers : une tâche en cours dont la session a disparu
est une tentative en échec (`interrupted`).
<!-- translates: e305850e30b167ab5013cd8bba8a5b8eec09a686 -->
