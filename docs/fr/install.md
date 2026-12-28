# Installer et mettre à jour les binaires

[English](../en/install.md)

`spillway-env install` installe, à une même version, les binaires dont un environnement a besoin,
pris dans les releases GitHub de Spillway. Linux seulement.

| Environnement | Qui le lance | Où |
| --- | --- | --- |
| Distant | root | `/usr/local/bin`, non modifiable par les agents |
| Local (poste de travail) | l'opérateur, sans root | `~/.local/bin` |

Chaque environnement reçoit les binaires de ses rôles :

| Rôle | Binaires |
| --- | --- |
| tous | `spillway-env`, `spillway-log` |
| `sensei` | `spillway`, `spillway-project` |
| `runner` | `spillway-project` |
| `orchestrator` | `spillway-orchestrator` |

Les rôles sont ceux des réglages de l'environnement. `--roles` sert à la première installation, quand
ils n'en déclarent encore aucun : une fois les binaires en place, `install` y écrit les rôles, et
`spillway-env setup` les garde. Pour les changer ensuite, voir la fin de
la [première installation](#première-installation).

Sur un environnement distant, `install` ne crée pas le fichier de réglages (`bootstrap.sh` s'en
charge). Sans ce fichier, il dit que les rôles restent à déclarer.

N'y montez pas les disques avec l'option `discard` dans `/etc/fstab` : la suppression des conteneurs
et des volumes attend alors le disque. Préférez le nettoyage hebdomadaire :
`systemctl enable --now fstrim.timer`, en root.

## Première installation

Aucun binaire n'est encore là : téléchargez `spillway-env` seul, vérifiez-le, et laissez-le faire le
reste. Sur un environnement distant, faites-le en root (depuis le compte opérateur, `su -` ; voir le
[compte opérateur](../../scripts/vps-dev-setup/README.md#operator-account)), pour que le dossier
ci-dessous appartienne à root.

```bash
VERSION=x.y.z                      # an exact version, never "latest"
ROLES=dev                          # or dev,orchestrator; on a workstation: sensei,dev
base=https://github.com/julien-Lachaux/Spillway/releases/download/v$VERSION
cd "$(mktemp -d)"
file=spillway-env                  # on ARM64: spillway-env-aarch64-unknown-linux-gnu
curl --fail --location -O "$base/$file" -O "$base/checksums.txt"
grep " $file\$" checksums.txt | sha256sum --check --strict &&
  chmod +x "$file" &&
  "./$file" install --version "$VERSION" --roles "$ROLES"
```

`install` déclare ces rôles, et [`setup`](spillway-env.md), à lancer ensuite, les garde. Pour les changer
plus tard : `spillway env set-roles <name> dev,orchestrator` depuis le poste, ou `spillway-env
environment request-roles` sur un poste lui-même.

## Mise à jour

```bash
spillway-env install --version x.y.z      # as root on a remote environment
```

`spillway env versions`, sur le poste, dit pour quels environnements une release plus récente est à
installer ([états](environments.md#commandes)).

**Quand la nouvelle version est la première qui demande des dépôts fiables**, suivez cet ordre :

1. Sur chaque environnement, mettez dans [`SPILLWAY_TRUSTED_REPOS`](spillway-env.md#réglages) les dépôts dont les
   agents peuvent tourner en mode `standard`. Une version plus ancienne l'ignore.
   Sur un environnement distant, ces dépôts restent fiables quand le compte opérateur reprend
   [la liste](spillway-env.md#dépôts-fiables).
2. Mettez à jour `spillway-env` sur chaque environnement.
3. Mettez à jour l'orchestrateur.

Ensuite, modifiez la liste avec `spillway-env trust add|remove`, pas dans les réglages.

Dans un autre ordre, les agents des projets en mode `standard` s'arrêtent jusqu'à ce que ce soit fait.

## Ce qui est garanti

- Chaque binaire est comparé au `checksums.txt` de la release et doit répondre à `--version` avec la
  version demandée. Au moindre échec, rien n'est remplacé.
- Il ne revient jamais à une version antérieure. Pour l'imposer, supprimez d'abord les fichiers.
- Il ne remplace que les fichiers qu'il a installés (notés dans `/var/lib/spillway/installed.json`, ou
  `~/.local/state/spillway/installed.json`). Tout autre fichier, comme le `spillway-env` en Bash,
  arrête l'installation : déplacez-le vous-même.
- Un binaire dont plus aucun rôle n'a besoin est nommé, pas supprimé.
- Les licences des logiciels contenus dans les binaires vont dans
  `/usr/local/share/doc/spillway/THIRD-PARTY-LICENSES.txt`, ou sous `~/.local/share` sur un poste. Les mises à jour
  les remplacent aussi.

## La signature de la release

Une fois que root a placé la
[clé publique des releases](releases.md#2-la-clé-publique-sur-chaque-environnement) dans
`/etc/spillway/release.pub`, `install` exige aussi `checksums.txt.minisig` : une signature de
`checksums.txt` par cette clé, qui nomme `v<version>`. C'est la vérification que fait `self-update`, y
compris sur un poste de travail.

| `/etc/spillway/release.pub` | Ce que fait `install` |
| --- | --- |
| Contient la clé | Installe une release signée par elle. Une signature absente ou fausse n'installe rien. |
| Présent, mais sans clé utilisable | N'installe rien (`not_configured`). |
| Absent | Ne vérifie que les sommes de contrôle, et dit `signature not checked` (`"signature": "not_checked"` avec `--json`). |

Sans la signature, la somme de contrôle détecte un téléchargement abîmé ou échangé, pas une release
elle-même falsifiée. Une release publiée sans signature ne peut pas s'installer sur une machine qui a la
clé.

`install` ne peut pas vérifier le `spillway-env` que vous avez téléchargé à la main pour le lancer. Pour
le vérifier aussi, avec [minisign](https://jedisct1.github.io/minisign/) 2 ou plus récent et la clé
publique dans `release.pub`, téléchargez `checksums.txt.minisig`, puis avant toute autre chose :

```bash
minisign -V -p release.pub -m checksums.txt -x checksums.txt.minisig   # the trusted comment must name v$VERSION
```

Debian 13 fournit minisign 0.12, qui [ne peut pas la vérifier](releases.md#1-la-clé) : vérifiez sur le
poste, puis copiez le binaire sur l'environnement.

## Mises à jour sans intervention

Sur un environnement distant, le service root mis en place par `spillway-env setup` lance
`spillway-env self-update`, qui vérifie une signature, puis les sommes de contrôle, et revient en arrière
si un binaire ne répond pas. Il n'installe rien tant que la clé publique des releases n'est pas dans
`/etc/spillway/release.pub` (voir
[releases](releases.md#2-la-clé-publique-sur-chaque-environnement)). Voir
[les demandes et le service de mise à jour](spillway-env.md#demandes-et-service-de-mise-à-jour).

Pour la CI d'un projet, voir [spillway-project](spillway-project.md#ci).
<!-- translates: 8b8d0c7ec3c34793ae02face1b6d1bafb2d5ae69 -->
