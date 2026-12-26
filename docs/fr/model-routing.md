# Choix des modèles : guide d'utilisation

[English](../en/model-routing.md)

La matrice dit quels modèles existent et à quel niveau de difficulté chacun peut servir. C'est un seul fichier,
`routing.toml`, écrit par l'opérateur uniquement. Aucune commande de Spillway ne le change. À partir de lui et du
[journal des tentatives](spillway-log.md), Spillway choisit le modèle d'une tâche et propose des corrections que vous
appliquez à la main.
Spécification : [spec-model-routing.md](../../specs/spec-model-routing.md).

| Étape | Commande |
| --- | --- |
| [Écrire et vérifier la matrice](#écrire-et-vérifier-la-matrice) | `spillway routing check`, `show` |
| [Choisir un modèle](#choisir-un-modèle) | `spillway-orchestrator routing pick` |
| [Enregistrer les tentatives](#enregistrer-les-tentatives) | `spillway-log start`, `finish`, `review` |
| [Lire le tableau de suivi](#lire-le-tableau-de-suivi) | `spillway-log stats` |
| [Faire le bilan de la semaine](#revue-hebdomadaire) | `spillway routing review`, `proposals` |
| [Approuver une tâche du niveau le plus haut](#approuver-une-tâche-du-niveau-le-plus-haut) | `spillway-log approve` |

Aussi : [projets privés](#projets-privés), [limites de sécurité](#limites-de-sécurité).

`spillway orchestrator configure` copie `routing.toml` vers un
[orchestrateur distant](orchestrator.md#un-orchestrateur-distant).

Pas encore faite : l'enveloppe de session qui enregistre les tentatives d'elle-même. Aucune commande n'appelle un modèle.

Les exemples utilisent les noms fictifs de la
[matrice d'exemple](../../crates/spillway-routing/examples/routing.toml) et peuvent être lancés dans l'ordre depuis la
racine du dépôt, avec les binaires dans le `PATH`. Ils écrivent dans votre dossier personnel : pour les essayer sans
toucher à votre matrice ni à votre journal, lancez d'abord
`export HOME=$(mktemp -d); unset XDG_CONFIG_HOME`.

## Écrire et vérifier la matrice

```bash
mkdir -p ~/.config/spillway
cp -i crates/spillway-routing/examples/routing.toml ~/.config/spillway/routing.toml
spillway routing check     # valid: <path> (levels: 5, models: 7)
spillway routing show
```

Remplacez les noms fictifs par vos modèles, puis relancez `check` après chaque modification : un fichier refusé arrête
`show`, `pick`, `review`, `spillway-log start` et `spillway-log approve`.

### Le fichier

**Où il se trouve.** Emplacement par défaut : `$XDG_CONFIG_HOME/spillway/routing.toml`, sinon
`~/.config/spillway/routing.toml` ; sous Windows `%APPDATA%\spillway\routing.toml`. `--file <path>` en lit un autre.
Partez de l'[exemple](../../crates/spillway-routing/examples/routing.toml), dont les noms sont fictifs.

| Table | Clés |
| --- | --- |
| racine | `format = 1` |
| `[parameters]` (facultatif) | voir plus bas |
| `[[levels]]` | `number` (à partir de 1, sans trou), `meaning` (1 à 200 caractères) |
| `[[models]]` | `id`, `provider`, `access` (`free` ou `subscription`), `level`, `lane` (`agent` par défaut, ou `single`), `validation` (false par défaut), `private_code` (false par défaut) |
| `[projects.<id>]` | `default_level_5` (false par défaut), `private` (true par défaut) |
| `[agents.<role>]` | `default_level_5` |

- **Ordre dans un niveau et une file** : les modèles gratuits d'abord, puis ceux par abonnement ; dans chaque catégorie,
  l'ordre du fichier.
- **Validation.** Le niveau déclaré le plus haut est celui qui demande l'accord de l'opérateur (le niveau 5 dans une
  matrice à cinq niveaux). Chacun de ses modèles doit porter `validation = true`, et aucun autre ne le peut.
- **`default_level_5`** laisse un projet ou un rôle d'agent utiliser ce niveau le plus haut sans approbation par tâche.
  `project-lead` et `review-release` l'ont, sauf si le fichier le met à `false`. Les rôles sont `project-lead`,
  `lead-architect`, `dev-back`, `dev-front`, `qa-back`, `qa-front`, `fixer`, `review-code`, `review-pr`,
  `review-security`, `review-accessibility` et `review-release`.
- **`private_code`** dit que le modèle peut recevoir du code privé. Laissez-le désactivé pour tout fournisseur qui
  pourrait enregistrer les prompts.
- **Un projet est privé** sauf si `[projects.<id>]` dit `private = false` : un projet que le fichier ne liste pas est
  donc privé. Un projet privé ne reçoit que des modèles avec `private_code`.
- **Identifiants** (`id`, `provider`, projet) : 1 à 128 lettres, chiffres ou `. _ : / -`, commençant par une lettre ou un
  chiffre. L'`id` d'un modèle peut aussi avoir un `@` ; un identifiant de projet n'a pas de `/`.
- Écrivez l'`id` d'un modèle sous la forme `provider/model@version`, la seule qu'enregistre
  [`spillway-log`](spillway-log.md). `check` ne l'exige pas encore.
- Ne mettez jamais la clé d'un fournisseur dans ce fichier. Les clés inconnues sont refusées.

| Paramètre | Défaut | Accepté | Sens |
| --- | --- | --- | --- |
| `max_failures` | 2 | 1 à 10 | échecs avant qu'une tâche monte d'un niveau |
| `min_success` | 0.5 | au-dessus de 0, jusqu'à 1 | plancher de succès d'un niveau |
| `min_attempts` | 10 | 1 à 10000 | en dessous : pas assez de données |
| `swap_margin` | 0.15 | 0 à 1 | écart de coût qui échange l'ordre de deux modèles |
| `max_unavailable` | 0.5 | au-dessus de 0, jusqu'à 1 | part d'échecs de quota qui retire un modèle |
| `max_wait_hours` | 24 | 1 à 720 | plus longue attente acceptable pour un quota |

### Le vérifier et le lire

```text
spillway routing check [--file <path>] [--json]
spillway routing show [--level <n>] [--lane agent|single] [--file <path>] [--json]
```

`check` refuse : un niveau inconnu ; des numéros de niveau avec un trou ou un doublon ; un niveau sans modèle dans la
file `agent` ; un modèle du niveau le plus haut sans `validation = true`, ou un autre modèle qui l'a ; un modèle listé
deux fois dans une file ; un paramètre hors limites ; un identifiant invalide ; un rôle d'agent, une clé ou une valeur
inconnus ; un `format` non pris en charge ; un fichier de plus de 256 Kio. Une erreur de syntaxe ou de type est signalée
seule, avec sa ligne ; sinon, tous les refus sont listés.

`show` affiche une ligne par modèle, dans l'ordre du choix, puis le sens des niveaux et qui utilise le niveau le plus
haut par défaut. Il refuse un fichier invalide, comme `check`.

`--file <path>` vérifie ou montre un autre fichier, par exemple une copie en cours de modification. `--level` et `--lane`
restreignent `show`.

Code de sortie : `0` fait, `2` usage ou matrice invalide (ou pas de fichier), `1` erreur interne.

Avec `--json`, un résultat ou un fichier refusé est un objet sur stdout, avec `contract: 1` et `ok` ; un fichier refusé a
`problems`, chacun avec `message` et `line` (ou `null`). Une erreur d'usage est toujours du texte simple sur stderr.

## Choisir un modèle

```text
spillway-orchestrator routing pick --level <n> --lane agent|single --project <id>
       [--agent <role>] [--task <id> --repo <owner/repo> --approval <approval-id>]
       [--failures <n>] [--exclude <model>,...] [--json]
```

Il affiche un identifiant de modèle sur stdout et la raison sur stderr. Il ne lit la matrice qu'à son emplacement par
défaut, et n'appelle aucun modèle. Avec la matrice d'exemple, où le projet `demo` n'est pas listé et est donc
[privé](#projets-privés) :

```bash
pick="spillway-orchestrator routing pick --lane agent --project demo"
$pick --level 2                  # provider-b/example-medium@1
$pick --level 2 --failures 2     # provider-b/example-large@1, after two failures
$pick --level 2 --exclude provider-b/example-medium@1    # provider-b/example-large@1
$pick --level 1 --json           # goes up to level 2: no level 1 model takes private code
$pick --level 4 || echo "exit $?"    # exit 4: nothing left, the task waits
```

Un projet public reçoit d'abord le modèle gratuit :

```bash
spillway-orchestrator routing pick --level 2 --lane agent --project example-public-project
# provider-a/example-medium-free@1
```

Les règles :

1. Le niveau est celui du brief (`--level`). Un projet ou un rôle d'agent avec `default_level_5` a toutes ses tâches au
   niveau le plus haut.
2. `--failures` est le nombre de tentatives en échec de la tâche jusqu'ici (tests rouges ou revue refusée) : le niveau
   monte d'un cran tous les `max_failures` échecs. Continuez de donner le niveau du brief, pas celui de la dernière
   tentative.
3. Dans le niveau et la file : le premier modèle, dans l'ordre ci-dessus, qui n'est pas dans `--exclude` (quota épuisé,
   injoignable, déjà en échec) et, pour un projet privé, qui a `private_code`. Un nom de `--exclude` que la matrice n'a
   pas est ignoré.
4. Plus rien : le niveau suivant, jamais un niveau inférieur.
5. Le niveau le plus haut ne sert qu'avec un `default_level_5` ou une
   [approbation](#approuver-une-tâche-du-niveau-le-plus-haut). Sans l'un des deux, le choix s'arrête en dessous.

Une tâche déjà au niveau le plus haut ne peut plus monter : d'autres échecs l'y laissent, et la raison le dit. Le choix
peut alors rendre le modèle qui vient d'échouer : nommez-le dans `--exclude` pour avoir le suivant. Quand il n'en reste
aucun, le choix sort avec `4`.

| Code de sortie | Sens |
| --- | --- |
| `0` | un modèle a été choisi |
| `2` | entrée, matrice ou référence d'approbation invalide |
| `4` | aucun modèle disponible : la tâche attend |
| `5` | la tâche est au niveau le plus haut et rien ne l'autorise : demandez une approbation |
| `1` | erreur interne |

Avec `--json`, stdout est un objet avec `contract: 1` et `ok` : `model`, `provider`, `access`, `level`, `lane`,
`picked_by` (la valeur pour `spillway-log start --picked-by`), `private` et `reason` ; ou `code` et `message` en cas de
refus (une erreur d'usage est du texte simple).

## Enregistrer les tentatives

Une tentative, c'est un `start`, un `finish`, puis autant de `review` que voulu. Toutes les options et les valeurs
acceptées sont dans [`spillway-log`](spillway-log.md).

```bash
id=$(spillway-log start --task T-12 --repo acme/demo --type code --level 2 \
       --model provider-b/example-medium@1 --agent dev-back --language rust \
       --lane agent --picked-by matrix --project demo)
spillway-log finish "$id" --outcome done --tests-first-pass yes --attempts 1 \
       --escalated no --tokens-in 52000 --tokens-out unknown
spillway-log review "$id" --verdict accepted --reviewer provider-a/example-small@1
spillway-log show "$id"
spillway-log chain T-12          # every attempt of the task, in order
```

- Utilisez `--outcome quota` ou `error` quand c'est le quota ou l'exécuteur qui a échoué : cela ne compte pas contre le
  succès du modèle. Puis choisissez de nouveau avec `--exclude`.
- Une tentative que personne ne relit n'est pas un succès dans le tableau de suivi.
- Après un échec, donnez l'identifiant précédent avec `--escalated-from`.
- Le modèle est enregistré tel que vous le donnez : `start` ne vérifie ni que la matrice le liste, ni qu'il peut recevoir
  du code privé.

## Lire le tableau de suivi

```bash
spillway-log stats
spillway-log stats --level 2 --language rust --since 2026-01-01
spillway-log stats --json
```

Une ligne par agent, langage, niveau, file et modèle. Lisez `SUCCESS` avec son compte et son `95% INTERVAL` :
`100% (1/1)` avec `21-100%` ne dit presque rien. `n/a` signifie qu'il n'y a rien par quoi diviser. Chaque chiffre est
défini dans [le tableau de suivi de `spillway-log`](spillway-log.md#tableau-de-suivi), avec `--file` pour lire les
journaux de plusieurs machines.

## Revue hebdomadaire

```text
spillway routing review [--since YYYY-MM-DD] [--format table|markdown|json | --json]
       [--file <journal>]... [--matrix <path>] [--env <destination>]...
spillway routing proposals [--json]
spillway routing schedule install|remove|status
```

`review` propose des changements de la matrice d'après le journal. Il n'appelle aucun modèle et n'écrit jamais
`routing.toml`.

- **Journaux.** Sans `--file`, le journal de cette machine et ceux des environnements, collectés en SSH (voir
  [la revue hebdomadaire](weekly-review.md), qui décrit aussi `schedule`). Avec `--file`, les fichiers nommés remplacent
  le journal local. Un événement présent deux fois compte une fois. Une ligne illisible est signalée et écartée. `--file`
  est un journal ; la matrice, c'est `--matrix`.
- **Période.** Les chiffres couvrent les tentatives commencées dans les 8 dernières semaines, ou depuis `--since`. « La
  semaine », ce sont les 7 derniers jours.
- **Rapports enregistrés.** Chaque exécution écrit `<date>.md` et `<date>.json` (date UTC, mode 600) dans
  `~/.local/state/spillway/routing-reviews`, à la place de ceux du même jour. `proposals` les liste, le dernier en
  premier.

Pour voir une proposition, enregistrez dix tentatives refusées d'un modèle (le `min_attempts` par défaut) :

```bash
for i in 1 2 3 4 5 6 7 8 9 10; do
  a=$(spillway-log start --task F-$i --repo acme/demo --type code --level 3 \
        --model provider-b/example-large@1 --agent dev-back --language rust \
        --lane agent --picked-by matrix --project demo)
  spillway-log finish "$a" --outcome done --tests-first-pass no --attempts 2 \
        --escalated no --tokens-in 40000 --tokens-out 2000
  spillway-log review "$a" --verdict rejected --reviewer operator
done
spillway routing review
spillway routing proposals
```

### Lire le rapport

Le rapport a, dans cet ordre : `PROPOSALS` (numéro, proposition, niveau, file, modèle, changement), `EVIDENCE` (raison,
chiffres et identifiants des tentatives de chacune), `NOTES` quand quelque chose mérite d'être su sans qu'un changement
soit proposé, `NOT ENOUGH DATA`, puis le tableau de suivi par modèle et par agent et langage. L'exemple donne :

```text
NUMBER  PROPOSAL   LEVEL  LANE   MODEL                       CHANGE
1       move down  3      agent  provider-b/example-large@1  move from level 3 to level 2 (it is the only model of its level: add another one first)
```

Avant d'en appliquer une, regardez ses tentatives (`spillway-log show <id>`) : le journal peut être écrit par n'importe
quel processus du compte. Un code de sortie autre que `0` signifie qu'il n'y a pas de rapport : `2` pour un usage
invalide, une matrice refusée ou absente ou un `--file` qui n'existe pas, `1` pour une erreur interne, comme un journal
illisible.

### Propositions

Chaque proposition porte sa raison, ses chiffres et les identifiants des tentatives sur lesquelles elle repose. Le
rapport finit par le tableau de suivi par modèle, puis par agent et langage. Ci-dessous, « tentatives » désigne celles
qui sont terminées, sans `quota` ni `error`, au niveau et dans la file du modèle.

| Proposition | Faite quand |
| --- | --- |
| move down (descendre) | au moins `min_attempts`, et la borne haute de l'intervalle de succès à 95 % est sous `min_success` |
| move up (monter) | au moins `min_attempts` ; la borne basse de l'intervalle est au-dessus du succès médian des modèles du niveau (deux ou plus avec `min_attempts`) ; un premier passage au moins égal à celui du meilleur modèle du niveau supérieur (un ou plus avec `min_attempts`) |
| reorder (réordonner) | deux modèles du même niveau, de la même file et du même accès, chacun avec `min_attempts` qui donnent leurs tokens : le second coûte moins cher par succès que le premier, de plus de `swap_margin`, en part du coût du premier |
| place (placer) | un modèle que la matrice n'a pas dans cette file, avec `min_attempts` choisies par l'opérateur à un niveau, et un succès d'au moins `min_success` ; le niveau le plus bas dans ce cas |
| retire (retirer) | au moins `min_attempts` commencées (tous niveaux de la file) et plus de `max_unavailable` d'entre elles finies par `quota` ; ou au moins `min_attempts` terminées dans la semaine, aucune `done` (`error` mis à part) |
| raise load (augmenter la capacité) | dans la semaine, une tâche finie par `quota` a repris plus de `max_wait_hours` plus tard |
| not enough data (pas assez de données) | un modèle avec moins de `min_attempts`, listé avec son compte |

La revue reste du côté prudent :

- Une tentative `done`, sans escalade et jamais relue compte comme un succès contre une descente, et comme un échec pour
  une montée, un placement ou le côté le moins cher d'un réordonnancement.
- Rien n'entre dans le niveau le plus haut, ni n'en sort, et rien n'y est placé. Un modèle sous le plancher au niveau 1 ou
  au niveau le plus haut est signalé dans une note.
- Une attente ne se voit qu'une fois que la tâche a repris : une tâche qui attend encore, ou que le choix a refusée avant
  toute tentative, n'apparaît pas.
- Un modèle listé dans la matrice sans la forme `provider/model@version` ne correspond jamais au journal.

### Appliquer une proposition à la main

| Proposition | Modification de `routing.toml` |
| --- | --- |
| move down, move up | changer le `level` du modèle |
| reorder | déplacer son bloc `[[models]]` avant l'autre |
| place | ajouter un bloc `[[models]]` : `id`, `provider`, `access`, `level`, `lane`, `private_code` |
| retire | supprimer le bloc de cette file |
| raise load | ajouter un modèle, ou un autre accès, à ce niveau |

Puis lancez `spillway routing check` et `spillway routing show`, et copiez le fichier sur les autres machines qui
choisissent.

Un niveau doit garder au moins un modèle dans la file `agent`. Un déplacement ou un retrait qui en laisserait un sans
modèle, seul ou avec les autres, le dit dans son changement. Dans l'exemple, `provider-b/example-large@1` est seul au
niveau 3 : le descendre comme proposé est donc refusé tant qu'un autre modèle ne prend pas sa place. Changez son `level`
en `2`, et ajoutez :

```toml
[[models]]
id = "provider-b/example-large@2"
provider = "provider-b"
access = "subscription"
level = 3
private_code = true
```

```bash
spillway routing check
```

## Approuver une tâche du niveau le plus haut

Le niveau déclaré le plus haut (5 dans l'exemple) demande votre approbation, tâche par tâche, sauf pour les projets et
les rôles d'agent avec `default_level_5`. Le rédacteur du brief demande ; vous décidez. Lancez ces commandes sur la
machine qui choisit : `pick` lit l'approbation dans le journal de cette machine. Les tâches d'un orchestrateur
s'approuvent avec [`task.approve`](orchestrator.md#approuver-le-niveau-le-plus-haut).

```bash
spillway-orchestrator routing pick --level 5 --lane agent --project demo --task T-20 \
  || echo "exit $?"    # exit 5: ask for approval
approval=$(spillway-log approve --task T-20 --repo acme/demo --level 5 --by operator \
  --reason "changes authentication")
spillway-orchestrator routing pick --level 5 --lane agent --project demo \
  --task T-20 --repo acme/demo --approval "$approval"      # provider-d/example-top@1
spillway-log start --task T-20 --repo acme/demo --type code --level 5 \
  --model provider-d/example-top@1 --agent dev-back --language rust \
  --lane agent --picked-by matrix --project demo --approval "$approval"
```

- L'approbation nomme un dépôt, une tâche et un niveau. Elle ne vaut que pour cette tâche de ce dépôt, et seulement si son
  niveau est le plus haut.
- Elle sert à toutes les tentatives suivantes de la tâche : gardez son identifiant, aucune nouvelle approbation n'est
  demandée.
- Une approbation enregistrée avant que les approbations nomment un dépôt n'approuve rien. Elle reste dans le journal et
  les rapports ; enregistrez-la de nouveau avec la commande ci-dessus (`--repo`) et utilisez le nouvel identifiant.
- `start` la demande aussi, quand le niveau ou le modèle est du niveau le plus haut.
- Pour refuser, n'approuvez rien : baissez le niveau dans le brief et choisissez avec ce niveau. Un niveau plus bas
  n'atteint toujours le plus haut, par des échecs, qu'avec une approbation.

### Projets qui ont leurs propres agents

La définition gérée du rédacteur de brief porte cette règle. Un projet qui a déjà ses propres agents, ou qui n'utilise pas
encore Spillway, l'obtient en ajoutant ceci à ses consignes d'agents :

```markdown
- Whoever writes a task brief never chooses level 5 of the model matrix, nor asks for an
  Anthropic model, on their own. For a critical task they write why in the brief and mark it
  `awaiting-approval`. They never write the approval themselves.
```

## Projets privés

Un projet est privé sauf si la matrice dit le contraire, et un projet que le fichier ne liste pas l'est aussi :

```toml
[projects.example-public-project]
private = false
```

- Un projet privé ne reçoit que des modèles avec `private_code = true`, quel que soit son niveau. Quand il n'en reste
  aucun à un niveau, le choix monte ; quand il n'en reste aucun du tout, la tâche attend (code `4`).
- `private_code` est votre affirmation sur un fournisseur. Spillway ne peut pas vérifier ce que le fournisseur fait des
  prompts.
- Donnez à un projet privé au moins un modèle `private_code` à chaque niveau et dans chaque file que vous utilisez, sinon
  ses tâches tourneront plus haut que nécessaire.
- `--project` doit être l'identifiant de `[projects.<id>]` : mal orthographié, il est privé.

## Limites de sécurité

Le routage évite des erreurs. Il n'arrête pas un processus hostile.

- **Même compte, mêmes fichiers.** `pick` et `spillway-log` se fient à la matrice et au journal tels qu'ils sont sur le
  disque, trouvés par `HOME` et `XDG_CONFIG_HOME`. Un agent qui tourne sous votre compte peut modifier la matrice, ajouter
  une approbation ou des tentatives, ou faire pointer ces variables ailleurs.
- **Les appelants ne sont pas identifiés.** `--by` est un texte libre, et `approve` et `review` acceptent n'importe quel
  appelant. Que les agents ne se notent ni ne s'approuvent eux-mêmes est une règle, pas une contrainte technique.
- **Une approbation n'expire pas.** Elle sert à toutes les tentatives de sa tâche dans son dépôt. Utilisez des
  identifiants de tâche qui ne se répètent pas dans un dépôt.
- **Seul `pick` applique `private_code`.** Un modèle lancé sans lui, ou enregistré par `start`, n'est pas filtré.
- **Clés et contenu.** Aucune clé de fournisseur dans `routing.toml`. Le journal et les rapports ne contiennent que des
  métadonnées, noms de dépôts et de projets compris : ne mettez ni prompt, ni code, ni adresse privée dans une valeur.
<!-- translates: b0bb1b77399486edc372b6be2ced1cd1bb1031db -->
