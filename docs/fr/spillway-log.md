# `spillway-log` : le journal des tentatives

[English](../en/spillway-log.md)

`spillway-log` enregistre chaque tentative d'un agent sur une tâche : quel modèle, à quel niveau, comment elle
s'est terminée et ce qu'ont dit les revues. Les chiffres qui corrigent la matrice des modèles en sont tirés (voir
[la spec du routage](../../specs/spec-model-routing.md)) ; `spillway routing review` les propose
([revue hebdomadaire](model-routing.md#revue-hebdomadaire)). Chaque machine écrit son propre journal.

Il n'enregistre que des métadonnées. Ne mettez jamais un prompt, du code, une clé ou une adresse privée dans une
valeur.

## Une tentative

```bash
id=$(spillway-log start --task T-12 --repo acme/demo --type code --level 2 \
       --model provider/model@version --agent dev-back --language rust \
       --lane agent --picked-by matrix --project demo)

spillway-log finish "$id" --outcome done --tests-first-pass yes --attempts 1 \
       --escalated no --tokens-in 52000 --tokens-out unknown

spillway-log review "$id" --verdict accepted --reviewer provider/other-model@version
spillway-log show "$id"
```

Lancez les commandes ainsi, pour qu'un agent ne se note pas lui-même :

- `start` et `finish` : l'enveloppe de session ; tant qu'elle n'existe pas, l'opérateur, ou d'après la sortie des
  tests.
- `review` et `approve` : le relecteur ou l'opérateur, jamais l'agent qui a fait la tâche.

Le programme ne peut pas savoir qui l'appelle : c'est une règle, pas une contrainte technique.

## Commandes

| Commande | Effet | Affiche |
| --- | --- | --- |
| `start` | une nouvelle tentative | son identifiant |
| `finish <attempt-id>` | le résultat de l'exécution, une seule fois | rien |
| `review <attempt-id>` | un tour de revue ; tous sont gardés, le dernier verdict compte | rien |
| `approve --task <id> --repo <owner/repo> --level <n> --by <who> [--reason <text>]` | la validation de l'opérateur | l'identifiant de l'approbation |
| `show <attempt-id>` | une tentative, avec sa durée et ses revues | la tentative |
| `chain <task-id>` | les tentatives d'une tâche, dans l'ordre où elles ont commencé | les tentatives |
| `stats` | le tableau de suivi (plus bas) | une ligne par case |

`--json` fonctionne avec toutes les commandes. `spillway-log --help` liste les options.

## Tableau de suivi

```bash
spillway-log stats [--agent <a>] [--language <l>] [--level <n>] [--model <m>] \
       [--type <t>] [--since YYYY-MM-DD] [--file <journal>]... [--json]
```

Une ligne par (agent, langage, niveau, file, modèle). `--since` garde les tentatives commencées ce jour-là (UTC) ou
après. Les chiffres portent sur les tentatives terminées, sans celles qui ont fini par `quota` ou `error` :

| Chiffre | Définition |
| --- | --- |
| attempts | tentatives terminées |
| success | la dernière revue est `accepted` et il n'y a pas eu d'escalade ; avec son intervalle de Wilson à 95 %. Une tentative sans revue n'est pas un succès, et compte comme `unreviewed` |
| first pass | tests verts du premier coup, et aucune revue `changes` ou `rejected` |
| back-and-forths | moyenne des revues `changes` et `rejected` plus les nouveaux essais (`--attempts` moins 1) |
| escalations | tentatives terminées avec `--escalated yes` |
| median tokens | médiane de l'entrée + la sortie ; une tentative où l'une des deux est `unknown` est écartée et comptée |
| tokens per success | tokens des tentatives qui les donnent, divisés par les succès parmi celles-ci |
| unavailability | tentatives finies par `quota` / toutes les tentatives commencées, inachevées comprises |

Un chiffre sans rien par quoi diviser vaut `n/a` (`null` en JSON). `--json` affiche `{"cells": [...]}`, avec des taux
de 0 à 1 et les comptes `started`, `unfinished`, `quota` et `errors`.

### Journaux de plusieurs machines

Sans `--file`, le journal local est lu. Avec `--file`, seuls les fichiers nommés sont lus : nommez aussi le local s'il
doit compter. Un événement présent dans plusieurs fichiers compte une fois : le même journal peut donc être donné deux
fois, ou une ancienne et une nouvelle copie. Les tentatives se distinguent par leur identifiant ; un second début ou
une seconde fin, différents, de l'une d'elles sont signalés et écartés.

Le poste collecte lui-même les journaux des autres environnements pendant la [revue hebdomadaire](weekly-review.md).

## Valeurs

| Option | Accepté |
| --- | --- |
| `--task` | 1 à 100 lettres, chiffres, `.` `_` `#` `-` ; commence par une lettre ou un chiffre |
| `--repo` | `owner/repo`, groupes imbriqués permis |
| `--type` | `planning`, `code`, `tests`, `refactor`, `docs`, `commit-message`, `debug`, `deploy`, `env-setup`, `misc` |
| `--level` | 1 à 99 ; avec un fichier de matrice, un niveau qu'il déclare |
| `--project` | facultatif ; le projet tel que le nomme `[projects.<id>]` |
| `--model` | `provider/model@version` |
| `--agent` | `project-lead`, `lead-architect`, `dev-back`, `dev-front`, `qa-back`, `qa-front`, `fixer`, `review-code`, `review-pr`, `review-security`, `review-accessibility`, `review-release` |
| `--language` | un identifiant en minuscules ; `none` quand la tâche n'a pas de langage |
| `--lane` | `agent`, `single` |
| `--picked-by` | `matrix`, `escalation`, `fallback-up`, `operator` |
| `--escalated-from` | une tentative antérieure de la même tâche et du même dépôt |
| `--approval` | une approbation de la même tâche et du même dépôt, à ce niveau ou au-dessus |
| `--outcome` | `done`, `gave-up`, `quota`, `error` |
| `--attempts` | nombre d'essais dans la session, jusqu'à 10000 |
| `--tokens-in`, `--tokens-out` | un nombre, ou `unknown` quand l'exécuteur ne le donne pas (jamais 0 dans ce cas) |
| `--reviewer` | `provider/model@version`, ou `operator` |
| `--by`, `--reason` | une ligne de caractères affichables (64 et 500 au plus), sans secret évident |

`approve` refuse un `--by` ou un `--reason` qui contient un en-tête de clé privée, un préfixe de jeton connu, une URL
avec mot de passe ou une longue chaîne aléatoire, et n'enregistre rien ; le message ne répète jamais la valeur. Les
empreintes complètes de 40 ou 64 caractères et les UUID sont acceptés. C'est un filet de sécurité : un mot de passe
court, ou une clé d'exactement 40 caractères hexadécimaux, passe.

## Avec un fichier de matrice

Quand [`routing.toml`](model-routing.md) existe à son emplacement par défaut, `start` et `approve` refusent un niveau
qu'il ne déclare pas. `start` exige aussi `--approval` quand le niveau, ou le modèle, est du niveau le plus haut, sauf
si le projet (`--project`) ou le rôle d'agent l'a par défaut ; cette approbation doit être pour le niveau le plus haut.
Un fichier de matrice que refuse `spillway routing check` fait sortir les deux commandes avec `2`.

Une approbation porte sur une tâche d'un dépôt et sert à toutes les tentatives de cette tâche. Les lignes
d'approbation sans `repo`, écrites par des versions antérieures, sont toujours lues et exportées, mais `start` les
refuse et dit quelle commande `approve` les remplace. La version du format reste `1` : `repo` est un champ ajouté, que
les versions antérieures ignorent.

Sans fichier, tout niveau de 1 à 99 est accepté et `--approval` est facultatif. La lecture du journal ne dépend jamais
de la matrice.

## Codes de sortie

| Code | Sens |
| --- | --- |
| `0` | fait |
| `2` | entrée invalide ou identifiant inconnu ; rien n'a été écrit |
| `1` | erreur interne (le journal ne peut être ni lu ni écrit) |

Les messages d'erreur ne répètent jamais la valeur refusée.

`spillway-env` garde ses [appels](spillway-env.md#journal-des-appels) dans un autre fichier, `calls.jsonl`, écrit par la
même bibliothèque. `spillway-log` ne le lit pas.

## Le fichier du journal

`~/.local/state/spillway/attempts.jsonl`, mode `600` : un objet JSON par ligne et par événement, avec la version de
format `v`.

- Ajout seul. Une correction est un nouvel événement ; rien n'est réécrit.
- Les écritures prennent un verrou exclusif sur le fichier : des agents en parallèle ne risquent rien.
- Une ligne illisible (écriture coupée, modification à la main) est signalée sur la sortie d'erreur avec son numéro,
  gardée dans le fichier et écartée des résultats.
- Les identifiants sont une heure UTC et 6 caractères aléatoires : ils se trient par heure, et les journaux de
  plusieurs machines peuvent être fusionnés.

Tout processus du même compte peut écrire le fichier. C'est un outil de mesure, pas une preuve.
<!-- translates: 3a341ea21152c2e6ab311a6f52da5b1380c126b5 -->
