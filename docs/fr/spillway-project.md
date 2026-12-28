# spillway-project

[English](../en/spillway-project.md)

Le socle à l'intérieur de chaque projet : il copie les fichiers que gère Spillway, épingle la version de Spillway
dans `.spillway/lock.toml`, et vérifie que les deux sont intacts. Spécification :
[spec-spillway-project.md](../../specs/spec-spillway-project.md).

Il lui faut `git`, et `curl` pour les commandes qui téléchargent.

## Commandes

| Commande | Ce qu'elle fait | Réseau |
| --- | --- | --- |
| `init --version <x.y.z\|latest>` | Adopte Spillway : fichiers gérés, verrou, hook. | Oui |
| `sync` | Rétablit les fichiers gérés de la version épinglée. | Seulement si cette version n'est pas en cache |
| `check [--rev <commit>]` | Vérifie le projet. Lecture seule. | Jamais |
| `agents [--rev <commit>]` | Liste les [agents et conventions](#agents) du projet. Lecture seule. | Jamais |
| `upgrade --to <x.y.z\|latest>` | Passe à une version plus récente. | Oui |
| `fetch [--rev <commit>]` | Met la version épinglée dans votre cache, pour que `check` puisse tourner. Le projet ne change pas. | Seulement si cette version n'est pas en cache |
| `prune` | Retire les anciennes versions de votre cache. | Jamais |
| `brief prompt` | Affiche le prompt qui fait décrire le projet par un modèle. | Jamais |
| `brief import <file>` | Vérifie la réponse du modèle et écrit `.spillway/project.toml` ; une clé d'agent ou de convention absente du catalogue est refusée. | Jamais |
| `version` | Une ligne de JSON. | Jamais |

Toutes acceptent `--project-dir <path>`, `--json` et `--quiet`. Aucune ne pose de question, ne commite, n'indexe
ni ne pousse. `latest` est la release la plus récente qui n'est pas une pré-version, résolue au moment où la
commande tourne ; le verrou note le numéro exact. `stable`, `lts` et les plages sont refusés.

La commande de votre `PATH` passe la main à la version qui doit faire le travail : l'épinglée pour `sync` et
`check`, la demandée pour `init` et `upgrade`.

Sur un environnement, la version épinglée est aussi le minimum pour `spillway-env` : dans un workspace dont le
worktree épingle une version plus récente que la sienne, `workspace up`, `agent start`, le lancement des tests et
la lecture des changements répondent `project_requires_newer`. Mettez-y à jour `spillway-env`. `workspace down` et
les autres commandes de nettoyage continuent de fonctionner.

## Adopter un projet

```bash
spillway-project init --version latest
spillway-project brief prompt            # then 'brief import', to write .spillway/project.toml
git add -A && git commit
```

Le prompt liste les clés du [catalogue d'agents](../../specs/spec-agent-catalogue.md) que `agents` et
`conventions` acceptent. Une réponse avec une autre clé (`unknown_agent`, `unknown_convention`) n'écrit rien :
renvoyez au modèle la correction affichée.

Tant que `.spillway/project.toml` n'existe pas, `check` échoue avec `definition_missing`.

`init` refuse, et n'écrit rien, quand le projet a déjà un verrou (`already_initialised`), a encore le sous-module
Spillway (`submodule_present`, avec les étapes pour le retirer), ou a autre chose à la place d'un fichier géré
(`path_conflict`, tous listés).

Sous Windows, marquez le hook exécutable avant de commiter :
`git add --chmod=+x .spillway/hooks/pre-push`.

## Fichiers gérés

La liste n'est pas encore arrêtée au-delà des agents :

| Fichier | Ce que c'est |
| --- | --- |
| `.spillway/agents/<key>.md` | Une définition par [agent](#agents), actif ou non dans le projet. Première version. |
| `.spillway/agent-instructions.md` | Ce que suit tout agent, conventions comprises. |
| `.spillway/hooks/pre-push` | Le hook, pour la relecture. Git en lance une copie (voir plus bas). |
| `.spillway/schema/project-definition.schema.json` | Le schéma de la définition (l'emplacement peut changer). |

Le prompt de brief n'est pas géré. Ne modifiez pas un fichier géré : `check` le signale et `sync` le rétablit, en
perdant la modification. Un fichier que le verrou ne liste pas est à vous ; `sync` et `upgrade` ne l'écrasent pas.

Ces fichiers sont sous [MIT-0](../../crates/spillway-project/LICENSE-MIT-0), et non sous la licence Apache 2.0 de
Spillway : versionnez-les et publiez-les sans aucune mention. Votre projet garde sa propre licence.

`sync` a besoin d'un verrou lisible. Après un conflit de fusion dans `.spillway/lock.toml`, rétablissez d'abord un
des deux côtés du verrou depuis Git, puis lancez `sync`.

## Agents

Spillway déduit les agents et les conventions d'un projet de sa définition, sans modèle : `spillway-project agents`
liste chacun, actif ou non, avec la raison (`--json` aussi). Les règles sont dans
[spec-agent-catalogue.md](../../specs/spec-agent-catalogue.md).

- `project.surfaces` (`ui`, `service`, `library`, `cli`) choisit les agents côté front et côté back ; sans lui, les
  deux.
- `tests.unit` active `unit-tests` ; `tests.e2e` avec `workspace.up` active `e2e-tests`.
- `agents.<key>.enabled` et `conventions.<key>.enabled` l'emportent sur les règles.

Pour ajouter des consignes du projet à un agent ou à une convention, écrivez `.spillway/overlays/<key>.md` (ou le
chemin donné dans `overlay`) : UTF-8, 32 Kio au plus, un fichier ordinaire. Il est à vous : `spillway-project`
ne l'écrit jamais, et l'application de bureau [en propose un changement](projects.md#agents-dun-projet)
seulement quand vous le demandez. `check` signale aussi les clés inconnues, et avertit d'une surcouche d'un agent inactif (`overlay_unused`)
ou d'un agent désactivé dont d'autres ont besoin (`agent_dependency`).

## Règles

`.spillway/rules.toml` (facultatif, à vous) dit ce qui démarre tout seul : sur `push`, `pull-request` ou
`schedule`, un `agent` ou un `run`. Format : [spec-rules.md](../../specs/spec-rules.md).

```toml
schema_version = 1

[rules.nightly-audit]
title = "Nightly dependency audit"
on = "schedule"
at = "03:00"
run = ["make", "audit"]
```

`check` le valide, et avertit d'une règle dont l'agent est inactif dans le projet. Le fichier n'active rien :
l'opérateur active chaque règle par environnement ([orchestrator.md](orchestrator.md#règles)). Seule compte la
version de la branche de base.

## Le hook pre-push

`init`, `sync` et `upgrade` écrivent le hook dans `spillway-hooks/`, à l'intérieur du dossier Git commun du clone
(en général `.git/spillway-hooks/`), et fixent `core.hooksPath` à son chemin absolu. Tous les worktrees liés
lancent ce même fichier, et changer de branche ne le change pas. Le `.spillway/hooks/pre-push` commité n'est
jamais exécuté.

- Ils laissent Git tel quel, avec un avertissement, si `core.hooksPath` pointe ailleurs ou si le clone a déjà ses
  propres hooks. Un clone encore réglé sur `.spillway/hooks` par une version antérieure passe au nouveau dossier :
  lancez `spillway-project sync` dans chacun de ces clones. Rien ne le fait à votre place, et d'ici là Git lance
  toujours le fichier de l'arbre de travail.
- Dans un clone qui dépend du hook de Spillway (`core.hooksPath` vaut `.spillway/hooks` ou le dossier installé),
  `sync` et `upgrade` échouent (`hook_not_installed`, code 4) quand ils ne peuvent pas l'installer. Les fichiers
  gérés sont mis à jour quand même. Supprimez la cause, puis lancez `sync`. Là où le projet a ses propres hooks,
  cela reste un avertissement.
- Il y a un seul hook installé par clone. Quand un commit poussé contient un `.spillway/hooks/pre-push` différent,
  le hook avertit ; lancez `spillway-project sync` depuis cette branche.
- Un commit poussé sans `.spillway/lock.toml` n'est pas vérifié. Le hook le dit ; la CI reste le filet.
- Après le déplacement d'un clone, `core.hooksPath` nomme un dossier disparu et Git ne lance aucun hook. `check`
  avertit (`hooks_path_missing`) et `sync` répare.

Ce qu'on y perd : les autres hooks qu'un projet avait mis dans `.spillway/hooks` (`pre-commit`, `post-checkout`,
...) ne tournent plus, et `sync` les nomme. Un gestionnaire de hooks qui lit des fichiers versionnés n'est pas
protégé : ce qu'il lance suit toujours la branche extraite.

Avec votre propre gestionnaire de hooks, ajoutez une étape pre-push, lancée depuis la racine du projet :

```bash
spillway-project check --rev <commit>    # each commit being pushed
```

## CI

Téléchargez le binaire de la release épinglée, comparez son SHA-256 à l'entrée du verrou pour la cible de la CI,
puis lancez `spillway-project check`. Les deux valeurs viennent du verrou, jamais de « latest ». Pour un job Linux
`x86_64` :

```bash
version=$(sed -n 's/^version = "\([0-9A-Za-z.-]*\)"$/\1/p' .spillway/lock.toml)
sum=$(sed -n 's/^"\{0,1\}x86_64-unknown-linux-gnu"\{0,1\} = "\([0-9a-f]\{64\}\)"$/\1/p' .spillway/lock.toml)
dir=$(mktemp -d)
curl --fail --location -o "$dir/spillway-project" \
  "https://github.com/julien-Lachaux/Spillway/releases/download/v$version/spillway-project" &&
  echo "$sum  $dir/spillway-project" | sha256sum --check --strict &&
  chmod +x "$dir/spillway-project" &&
  "$dir/spillway-project" check
```

## Mettre à niveau

`upgrade --list` affiche les releases stables publiées (les 100 dernières), la plus récente en premier, et marque
celle qui est épinglée. Il lui faut le réseau et elle ne change rien.

`check` signale `lock_mismatch` quand le verrou ne liste pas exactement les fichiers gérés de la version qu'il
épingle, ou en note un différemment : lancez `sync` et relisez le diff.

`upgrade` refuse un retour en arrière (annulez plutôt le commit de mise à niveau), un fichier géré modifié ou
manquant, et des changements non commités du verrou, des fichiers gérés ou de la définition. Il affiche ce qu'il a
ajouté, changé et retiré ; relisez le diff et commitez-le.

Il ne retire des fichiers que sous `.claude/` et `.spillway/`.

Les définitions des agents étaient dans `.claude/agents/spillway-<key>.md`. Le premier `upgrade` vers une version
qui les a dans `.spillway/agents/` les déplace, dans le diff que vous relisez ; vos surcouches et vos propres agents de
`.claude/agents/` restent. D'ici là, `spillway-env` les lit à leur ancien emplacement. Claude Code ouvert à la main ne
propose plus les agents de Spillway : ils servent aux sessions que Spillway démarre.

Migrations de la définition : le cadre est en place, mais il n'existe qu'une version du schéma, donc aucune étape
de migration pour l'instant. Une définition plus ancienne est refusée (`definition_outdated`), et une définition
réécrite perdrait ses commentaires.

## Releases et cache

Les téléchargements viennent uniquement des releases GitHub de `julien-Lachaux/Spillway`, sans identifiants.
`HTTPS_PROXY` est respecté. Le `checksums.txt` de la release donne le SHA-256 par cible : le fichier
`spillway-project` est `x86_64-unknown-linux-gnu`, les autres cibles sont `spillway-project-<target>` (`.exe` sous
Windows). Un binaire est vérifié avant de pouvoir tourner, au téléchargement et à chaque démarrage depuis le cache.

### Signature

Avec une [clé publique des releases](releases.md) sur la machine, une release n'est téléchargée ou lancée que si
`checksums.txt.minisig` signe son `checksums.txt` avec cette clé, pour cette version. Le premier de ces fichiers qui
existe est la clé :

1. `/etc/spillway/release.pub` (Unix), placé là par root ;
2. le vôtre : `$XDG_CONFIG_HOME/spillway/release.pub`, sinon `~/.config/spillway/release.pub` ;
   `%APPDATA%\spillway\release.pub` sous Windows.

Rien dans un projet ne peut nommer une clé. Avec une clé :

- une signature fausse, une release publiée sans signature (404), ou une liste signée qui ne donne pas la somme de
  contrôle notée par le verrou, arrête la commande avant le téléchargement du binaire (`release_signature_invalid`,
  code 4) ; tout autre échec du téléchargement de la signature est `network_error` (code 4) ;
- un fichier de clé inutilisable l'arrête aussi (`io_error`, code 4) : le fichier suivant n'est pas essayé.

Sans clé, les sommes de contrôle sont prises sans signature, comme avant, et la commande le dit sur stderr (pas avec
`--quiet`).

`init`, `sync` et `upgrade` gardent la liste signée à côté du binaire dans votre cache, pour que les démarrages hors
ligne de la version épinglée (`check`, le hook) la vérifient de nouveau. Un binaire mis en cache sans elle, ou signé
avec une clé remplacée depuis, n'est pas lancé : lancez `spillway-project sync`, qui va chercher la signature. Le
cache système n'est pas vérifié ainsi : seul root y écrit, et c'est root qui donne la clé.

| Cache | Utilisé sur | Rempli par |
| --- | --- | --- |
| `/var/cache/spillway/project/` | Runners (Unix). Consulté en premier. | Root. Pas encore par cette commande. |
| `$XDG_CACHE_HOME/spillway/project/` ou `~/.cache/...` ; `%LOCALAPPDATA%` sous Windows | Poste de travail | `init`, `sync`, `upgrade`, `fetch` |

Le cache système doit appartenir à root et n'être modifiable que par root, sinon il est refusé.

Rien n'est retiré automatiquement. `prune` garde la version en cours et celle qu'épingle le projet courant ; la
version d'un autre projet est téléchargée de nouveau par son prochain `sync`.

## Codes de sortie

| Code | Sens |
| --- | --- |
| 0 | Fait, ou tout correspond. |
| 1 | Le projet a quelque chose à corriger. |
| 2 | Erreur d'usage. |
| 3 | Les fichiers sont plus récents que ce que ce binaire sait lire. |
| 4 | La machine est en cause : version absente ou corrompue, réseau, fichier illisible, hook non installé. |
<!-- translates: 2479a4ab6f32c18ba806e1561de67f378f6aa802 -->
