# Environnements et workspaces depuis le poste

[English](../en/environments.md)

`spillway env` et `spillway workspace` envoient les mêmes commandes à chaque environnement : un appel
direct de `spillway-env` pour `local` (ce poste, toujours dans la liste), SSH pour les autres. Les
commandes de l'environnement sont celles de [son contrat](spillway-env.md).

## Ajouter une machine

```bash
spillway env add dev-server-1 agent@dev-server-1
```

L'[application de bureau](desktop.md) fait la même chose depuis son écran « Ajouter un environnement ».

Le nom est unique (lettres minuscules, chiffres, `-`), l'adresse est `utilisateur@serveur`. Joignez la
machine par votre réseau privé (Tailscale), avec une clé : aucun mot de passe n'est jamais demandé, et
SSH ne doit rien avoir à demander. Un port ou un fichier de clé se règle dans `~/.ssh/config` pour le nom
du serveur.

La commande se connecte, affiche l'empreinte de la clé d'hôte de la machine et l'ajoute une fois que vous
avez confirmé. Comparez-la à ce qu'affiche `ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub` sur la
machine. Sans terminal, donnez-la avec `--fingerprint SHA256:...`. Cette clé est ensuite exigée à chaque
connexion ; si la machine est réinstallée, refaites `env rm` puis `env add`.

L'essai de connexion a lieu avant la confirmation : votre clé s'authentifie auprès de la machine, et rien
d'autre que `spillway-env version` n'y est lancé.

## Commandes

```bash
spillway env ls                      # state, version, roles, use and last contact
spillway env info dev-server-1       # roles and limits
spillway env versions                # what each one runs, and the newest release
spillway env set-limit local --max-workspaces 6
spillway env set-roles dev-server-1 dev,runner
spillway env rm dev-server-1         # nothing is erased on the machine
spillway workspace ls                # every environment; --env for one
spillway workspace up acme/demo fix/login --env dev-server-1
spillway workspace down demo-fix-login --env dev-server-1
```

`--json` écrit du JSON sur stdout. Les messages vont sur stderr. Code de sortie : 0 fait, 1 échec,
2 usage invalide, 3 contrat incompatible, 4 environnement injoignable.

La version d'un environnement est demandée avant toute action. L'action est bloquée quand les plages de
contrat ne se recoupent pas ; une version différente ne bloque rien à elle seule. Les limites et les
rôles sont des demandes : l'environnement décide, et donne sa raison quand il refuse. Une version de
`spillway-env` qui n'en implémente pas une le dit. Sur un environnement distant, `request accepted`
signifie que la demande est déposée : le service root l'applique ou la refuse ensuite, et `env info`
montre le résultat. `local` n'accepte que `set-limit`, de 1 à 16 workspaces ; `set-roles local` est
refusé. Un poste qui a `/etc/spillway/environment.conf` compte comme un environnement distant pour son
propre `spillway-env` : la plage de 1 à 16 ne s'applique pas, les plafonds de root oui.

`env versions` liste `spillway`, ainsi que `spillway-env` et `spillway-orchestrator` là où ils tournent, à
côté de la release stable la plus récente. Elle lit la liste publique des releases de GitHub, sans aucun
compte, et ne change rien.

| État | Sens |
| --- | --- |
| `up-to-date` | la release stable la plus récente, ou une version plus récente |
| `update-available` | une release stable plus récente est publiée ; rien n'est bloqué |
| `incompatible` | les plages de contrat ne se recoupent pas : toute action est bloquée |
| `unknown` | le programme n'a pas répondu, ou aucune release n'a pu être comparée |

`spillway-project` n'est pas listé : chaque projet épingle sa propre version. Si GitHub ou un
environnement est injoignable, c'est dit sur stderr, et la commande se termine quand même avec 0. Pour
mettre à jour, voir [installer et mettre à jour](install.md#mise-à-jour).

Le client n'a pas de commande pour choisir un runner ni pour demander une mise à jour : utilisez
[`spillway-env environment request-runner|request-update`](spillway-env.md#demandes-et-service-de-mise-à-jour)
sur l'environnement.

Quand le client est lancé avec `$SPILLWAY_MODEL` défini (un agent), les demandes déclarent ce modèle, et
`env add`, `env rm`, `env set-*` et `--force` sont refusés. Cela protège des erreurs, pas d'un agent qui
retire la variable.

## Quand une machine est injoignable

La connexion est abandonnée après 10 s. L'environnement est montré `stale`, avec ce qui a été lu en
dernier et quand ; `ls` se termine quand même avec 0. Un `up` ou un `down` qui perd sa connexion continue
sur l'environnement : lisez le résultat avec `spillway workspace ls`.

## Fichiers sur le poste

| Fichier | Contenu |
| --- | --- |
| `~/.config/spillway/environments.toml` | la liste, mode 600, partagée avec la [revue hebdomadaire](weekly-review.md) |
| `~/.config/spillway/known_hosts.d/<name>` | la clé d'hôte confirmée |
| `~/.local/state/spillway/client/<name>.json` | le dernier état lu |

`spillway env` réécrit la liste : les commentaires ajoutés à la main ne sont pas gardés. Une destination
écrite à la main comme un texte (`"dev-server-2"`) est toujours lue par la revue hebdomadaire, mais les
autres commandes n'agissent pas dessus tant que `env add` n'a pas confirmé sa clé.
<!-- translates: ff19872e68bb7bd649e88e9347a313c6cafeb9c6 -->
