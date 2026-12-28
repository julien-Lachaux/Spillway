# Releases

[English](../en/releases.md)

Une release couvre Linux et Windows, chacun sur x86_64 et ARM64. Elle contient `checksums.txt` et
`checksums.txt.minisig`, une signature [minisign](https://jedisct1.github.io/minisign/) des sommes de contrôle, et ces
fichiers :

| Fichier | Linux x86_64 | Linux ARM64 | Windows x86_64 et ARM64 |
| --- | --- | --- | --- |
| `spillway`, `spillway-project` | oui | oui | oui |
| `spillway-env`, `spillway-orchestrator`, `spillway-log` | oui | oui | non : un environnement est un système Linux (WSL compris) |
| `spillway-desktop`, l'[application de bureau](desktop.md#depuis-une-release) | oui | oui | oui |

Un fichier pour Linux x86_64 n'a pas de suffixe. Les autres finissent par leur cible : `-aarch64-unknown-linux-gnu`,
`-x86_64-pc-windows-msvc.exe` ou `-aarch64-pc-windows-msvc.exe`. `scripts/release/assets.sh` est la liste. Il n'y a pas
de version pour macOS.

`THIRD-PARTY-LICENSES.txt`, le même pour tous les systèmes, contient les [licences des
dépendances](#les-licences-des-dépendances).

La CI construit la release ; **l'opérateur la signe sur son poste**. La clé secrète et sa phrase de passe ne vont jamais
sur GitHub : ni dans le dépôt, ni dans un secret, ni dans un job.

| Qui | Fait |
| --- | --- |
| CI, `release native` (lecture seule) | compile sur chacun des quatre systèmes, avec une chaîne d'outils épinglée : l'application de bureau avec la vue embarquée, les binaires pour Linux ARM64 et ceux pour Windows ; les vérifie comme ci-dessous. Tourne aussi sur une pull request vers `main` |
| CI, `dependency-audit` (lecture seule) | écrit `THIRD-PARTY-LICENSES.txt`. Tourne sur chaque pull request |
| CI, `release build` (lecture seule) | vérifie l'étiquette, compile les binaires Linux x86_64 avec une chaîne d'outils épinglée sur Ubuntu 24.04, vérifie que les binaires répondent la version et tournent avec la glibc de Debian 13, écrit le `checksums.txt` de tous les fichiers |
| CI, `release draft` (peut écrire des releases) | crée une release **en brouillon** avec ces fichiers |
| Opérateur | vérifie et signe le brouillon, puis le publie |

Un brouillon est invisible pour `install`, `self-update` et `spillway-project`.

Les releases sont **immuables** (réglage du dépôt) : une fois publiée, une release garde ses fichiers et son
étiquette pour toujours. Rien ne peut non plus y être ajouté : tout, signature comprise, est donc déposé dans le
brouillon. Seuls le titre, les notes et les marques « pre-release » et « latest » peuvent encore changer.

## Les licences des dépendances

La plupart des licences, dont MIT et BSD, demandent que leur texte accompagne les programmes.
`scripts/release/licences.ts` les écrit toutes dans un seul fichier, d'après les fichiers de verrou : les crates liées
aux programmes sur chaque cible, la bibliothèque standard de Rust, les paquets npm de la vue et ses polices. Ne modifiez
jamais ce fichier à la main. Pour le lire, avec la chaîne d'outils Rust et Node 24 :

```bash
(cd crates/spillway/ui && npm ci --omit=dev --ignore-scripts)
node scripts/release/licences.ts THIRD-PARTY-LICENSES.txt
```

La CI échoue quand une dépendance n'a pas de texte, ou quand un paquet npm de la vue est sous une licence que le script
n'accepte pas (`.github/deny.toml` est la liste pour les crates). Un paquet sans texte à lui prend celui d'un paquet du
même dépôt. S'il n'y en a pas, copiez le texte de ses auteurs, depuis leur dépôt ou une version antérieure du paquet,
dans `scripts/release/licences/<paquet>.txt`.

## Une fois

L'identifiant de l'application de bureau est `dev.spillway.desktop` (`identifier` dans
`crates/spillway/src-tauri/tauri.conf.json`), arrêté le 2026-12-26. Ne le changez pas une fois une release
publiée : Windows garde sous ce nom les données de la vue web. La vue y garde la langue de la
documentation et la barre latérale repliée : un changement laisserait un dossier derrière lui et les perdrait.

### 1. La clé

Sur le poste, avec `minisign` 2 ou plus récent (`minisign -v`), `git` et `gh` (connecté) installés :

```bash
mkdir -p ~/.minisign && chmod 700 ~/.minisign
minisign -G -p ~/.minisign/spillway-release.pub -s ~/.minisign/spillway-release.key
```

Donnez-lui une phrase de passe (n'utilisez pas `-W`, qui laisse la clé sans protection). Gardez une copie de la
clé secrète et de la phrase de passe en lieu sûr, séparées l'une de l'autre.

minisign 2 crée une clé SLH-DSA (post-quantique), dont la moitié publique commence par `U0`, et dit que minisign
0.12 et les versions antérieures ne peuvent pas vérifier ses signatures. C'est attendu : les binaires de Spillway
les vérifient eux-mêmes, sans la commande `minisign`. Seule une vérification à la main demande minisign 2, que
Debian 13 n'a pas (elle fournit 0.12) : faites-la sur le poste. Une clé Ed25519 (`RW`, `minisign -G -E`)
fonctionne aussi, et toute version de minisign la vérifie.

### 2. La clé publique sur chaque environnement

Sur chaque environnement distant, en root (`su -`), avec les deux lignes de `spillway-release.pub` :

```bash
install -d -m 755 /etc/spillway
cat > /etc/spillway/release.pub     # paste the two lines, then Ctrl-D
chmod 644 /etc/spillway/release.pub
```

Tant que ce fichier n'existe pas, `self-update` n'installe rien. Seul root l'écrit : un agent ne peut donc pas
remplacer la clé.

Avec ce fichier, [`install`](install.md#la-signature-de-la-release) et `spillway-project` refusent aussi une
release que cette clé n'a pas signée. Sur un poste ou en CI sans root, `spillway-project` prend les deux mêmes
lignes dans [votre propre dossier de configuration](spillway-project.md#signature).

### 3. Les étiquettes sur la forge

Dans les réglages du dépôt, ajoutez un ruleset d'étiquettes pour `v*` qui réserve à l'opérateur la création, la
mise à jour et la suppression. C'est ce qui empêche quelqu'un d'autre de publier : les vérifications du workflow
se trouvent dans le commit étiqueté lui-même.

La règle s'applique aussi à vous : ajoutez le rôle de l'opérateur (« Repository admin ») à la **Bypass list** du
ruleset, toujours autorisé. Sinon, pousser l'étiquette répond « Cannot create ref due to creations being
restricted ». Corrigez alors la liste, puis poussez de nouveau l'étiquette ; ne désactivez pas le ruleset.

### 4. Releases immuables

Dans les réglages du dépôt, sous **Releases**, activez l'immuabilité des releases. Elle s'applique à une release
au moment de sa publication, pas aux brouillons.

## À chaque release

1. Fixez `version` dans le `Cargo.toml` racine (et `Cargo.lock`), écrivez les notes de version dans
   `docs/release-notes/vX.Y.Z.md`, limites connues comprises, et amenez ce commit sur `main`. La compilation
   refuse une étiquette que les binaires ne répondent pas, ou qui n'a pas de notes.
2. Étiquetez le commit de `main` et poussez l'étiquette :

   ```bash
   git fetch origin main
   git tag vX.Y.Z origin/main
   git push origin vX.Y.Z
   ```

3. Attendez l'exécution de la CI pour cette étiquette. Elle se termine par une release en brouillon.
4. Depuis un clone de Spillway, à jour :

   ```bash
   scripts/release/sign.sh vX.Y.Z ~/.minisign/spillway-release.key ~/.minisign/spillway-release.pub
   ```

   Le script vérifie que l'étiquette est sur `main`, télécharge le brouillon, compare chaque fichier à
   `checksums.txt` et l'affiche. **Comparez ces lignes avec le journal du job `release build`** : un fichier
   remplacé dans le brouillon s'y verrait. Il vous demande ensuite de taper l'étiquette, demande la phrase de
   passe par minisign, signe, vérifie la signature avec votre clé publique et la dépose.
5. Publiez avec le script, jamais depuis la page web ni avec `gh release edit`, qui ne vérifient rien :

   ```bash
   scripts/release/publish.sh vX.Y.Z ~/.minisign/spillway-release.pub
   ```

   Il télécharge de nouveau le brouillon et ne le publie que s'il contient exactement les fichiers d'une release,
   qu'ils correspondent à `checksums.txt`, et que la signature est là, de votre clé et pour cette version.
   **La publication ne peut pas être annulée.**

Le commentaire de confiance de la signature est `spillway vX.Y.Z` : la liste signée d'une version servie sous le
nom d'une autre est refusée.

## Une release qui s'est mal passée

**Avant la publication**, rien n'est perdu :

- La CI a échoué pour une raison étrangère au code (réseau, runner) : supprimez le brouillon s'il existe
  (`gh release delete vX.Y.Z`, sans `--cleanup-tag`), puis relancez les jobs en échec.
- Le code ou un fichier est mauvais : supprimez le brouillon et publiez une **nouvelle version**. Ne déplacez pas
  l'étiquette.

**Après la publication**, la release ne peut pas être réparée, et le nom de son étiquette ne peut plus jamais
servir, même si la release est supprimée :

1. Corrigez le code et publiez une nouvelle version (le numéro de correctif suivant). `self-update` ne revient
   jamais à une version antérieure : c'est donc aussi ainsi qu'un environnement quitte la mauvaise.
2. En attendant, marquez la mauvaise comme « pre-release », pour qu'aucun environnement ne la prenne de lui-même,
   et dites pourquoi dans ses notes :

   ```bash
   gh release edit vX.Y.Z --prerelease --notes "Do not install: <reason>. Use <new version>."
   ```

3. Ne la supprimez que si elle est dangereuse à lancer (un secret divulgué, une compilation compromise). Les
   projets dont le fichier de verrou épingle cette version ne peuvent alors plus la télécharger.

## Ce que couvre la signature

Elle dit que l'opérateur a publié ces fichiers. Elle ne dit pas que la compilation était saine : une dépendance
compromise finit dans des binaires qui seront signés. `self-update` n'installe jamais sans la clé ; `install` et
`spillway-project` ne vérifient la signature que là où une clé est configurée, et les seules sommes de contrôle
ailleurs. `spillway-project` ne la vérifie pas pour un binaire que root a mis dans le
[cache système](spillway-project.md#releases-et-cache).

## Clé perdue ou exposée

Il y a une seule clé, et aucune rotation automatique.

1. Générez une nouvelle paire (étape 1) sous un autre nom de fichier.
2. Remplacez `/etc/spillway/release.pub` sur **chaque** environnement distant (étape 2), et toute autre copie de
   la clé publique (poste, CI). D'ici là, un environnement refuse les releases signées avec la nouvelle clé, et
   garde ce qu'il fait tourner.
3. Signez la release suivante avec la nouvelle clé.

Une clé **perdue** ne change rien aux releases déjà publiées. Une clé **exposée** : faites d'abord l'étape 2,
partout, puis vérifiez les releases publiées et leurs fichiers, et retirez ceux que vous n'avez pas signés.
<!-- translates: fa4e6c5624a2bee37925584db19c6ef0a1f8a1bb -->
