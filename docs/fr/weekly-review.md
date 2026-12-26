# La revue hebdomadaire sur le poste

[English](../en/weekly-review.md)

`spillway routing review` fait un seul rapport des changements proposés à la matrice des modèles, d'après
les journaux des tentatives de tous les environnements. Il tourne sur le poste, n'appelle aucun modèle et
n'écrit jamais la matrice. Les règles des propositions sont dans
[la spec](../../specs/spec-model-routing.md), section « Weekly review ».

## Quels environnements sont lus

Le journal du poste est toujours lu. Les autres sont nommés dans `environments.toml`, à côté de
`routing.toml` (`$XDG_CONFIG_HOME/spillway/` ou `~/.config/spillway/`), comme destinations SSH :

```toml
environments = ["dev-server-1", "agent@dev-server-2.example.com"]
```

```bash
chmod 600 ~/.config/spillway/environments.toml
```

Les machines ajoutées avec [`spillway env add`](environments.md) sont dans le même fichier, sous forme de
tables ; leur clé d'hôte confirmée est exigée quand leur journal est collecté.

Ce fichier reste sur le poste. Contrairement à `routing.toml`, ne le copiez jamais sur un environnement, où
des agents pourraient le lire. La revue le refuse quand d'autres comptes peuvent le lire ou l'écrire.

`--env <destination>` en ajoute une pour une seule exécution et peut être répété. Une destination ne peut
ni être vide, ni commencer par `-`, ni contenir d'espace. Un port, un utilisateur ou une clé se règle de
préférence dans `~/.ssh/config`, avec le nom du `Host` comme destination. Avec `--file <journal>`, les
fichiers nommés remplacent le journal local et `environments.toml` n'est pas lu.

## Comment un journal est collecté

Pour chaque destination, en même temps :

```bash
ssh -a -x -T -o ClearAllForwardings=yes -o BatchMode=yes -o ConnectTimeout=15 \
    -o ForwardAgent=no -o ForwardX11=no -o PermitLocalCommand=no \
    -o ControlMaster=no -o ControlPath=none -- <destination> spillway-env rpc
```

avec une requête [`journal.export`](spillway-env.md#journal-des-tentatives) sur l'entrée standard. SSH ne
demande rien : la clé d'hôte doit déjà être connue et la clé utilisable sans question. Une réponse est
limitée à 16 Mio et 60 secondes. Chaque événement est validé de nouveau sur le poste ; un événement présent
dans deux journaux compte une fois. La sortie d'erreur nomme au plus 20 lignes ignorées par journal et
compte les autres.

Les événements sont écrits par des agents : prenez-les comme des affirmations. Un environnement peut
ajouter des tentatives ou des revues qui changent une proposition, y compris des revues de tentatives
faites ailleurs. Chaque proposition liste les tentatives sur lesquelles elle repose : vérifiez-les avant de
modifier la matrice.

## Environnements qui ne peuvent pas être lus

Le rapport les nomme avec la raison (tableau, markdown et JSON), et `routing proposals` répète leurs noms.
Leurs tentatives manquent dans les chiffres : relancez la revue une fois qu'ils répondent. Le code de
sortie reste 0, puisqu'un rapport a été fait. En JSON, `environments` contient une entrée par destination :
`destination`, `collected`, `events`, `skipped_lines`, `error`.

| Raison | Quoi faire |
| --- | --- |
| `ssh ended with status 255` | vérifier `ssh -o BatchMode=yes <destination> true` |
| `its spillway-env has no 'journal export'` | mettre à jour Spillway sur cet environnement |
| `no answer within 60 s`, `larger than` | vérifier l'environnement et la taille de son journal |

## Chaque semaine

```bash
spillway routing schedule install   # can be run again
spillway routing schedule status
spillway routing schedule remove
```

`install` écrit `spillway-routing-review.service` et `.timer` dans `~/.config/systemd/user/` et active le
minuteur, sans root. La revue tourne le lundi à 09:00 ; un passage manqué parce que la machine était éteinte
a lieu à la prochaine ouverture de session. Relancez `install` si le programme `spillway` a changé de place.
Une unité du même nom que `spillway` n'a pas écrite est laissée telle quelle.

Lisez le résultat avec `spillway routing proposals`, et les messages des derniers passages avec
`journalctl --user -u spillway-routing-review.service`.

- Le service n'a pas de terminal et peut ne pas voir votre agent SSH. Une clé qui demande une phrase de
  passe ou un geste sur un matériel échoue alors, et l'environnement est signalé comme non collecté.
- Sans systemd (macOS, Windows, un conteneur), `install` et `status` le disent et n'écrivent rien : lancez
  `spillway routing review` depuis le planificateur du système.
- Les minuteurs utilisateur ne tournent que tant que l'utilisateur a une session, sauf si le « lingering »
  est activé (`loginctl enable-linger`).
<!-- translates: c4c541a78886d1101920186ed1cb868ff52af962 -->
