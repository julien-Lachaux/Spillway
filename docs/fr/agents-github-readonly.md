# Accès GitHub en lecture seule pour les agents

[English](../en/agents-github-readonly.md)

Les agents lisent GitHub (pull requests, exécutions, `git fetch`) avec un **jeton « fine-grained » en
lecture seule**. GitHub refuse lui-même leurs écritures. Seule la session de l'opérateur écrit sur GitHub.

## Où se trouve le jeton

| | |
|---|---|
| Fichier | `~/.config/agents-github/readonly.token` sur le poste de l'opérateur |
| Modes | fichier `600`, dossier `700` |
| Remplacement | `SPILLWAY_AGENT_TOKEN_FILE=/other/path` (une seule variable, lue par le lanceur uniquement) |
| Jeton | « fine-grained » (`github_pat_...`), en lecture seule : Contents, Pull requests, Actions, Commit statuses (+ Metadata). Aucune permission de compte. ~90 jours |

Jamais dans un dépôt, une ligne de commande, une configuration herdr, un journal ou un fichier
d'environnement.

## Lancer un agent

Tout agent du poste démarre par `spillway-agent-run` :

```bash
spillway-agent-run claude --agent reviewer
spillway-agent-run -- <command> [args...]
```

Installez-le **comme propriété de root**, pour qu'un agent ne puisse pas changer le lanceur de la session
suivante :

```bash
sudo install -m 755 scripts/vps-dev-setup/client/spillway-agent-run.sh /usr/local/bin/spillway-agent-run
```

Dans un onglet herdr, remplacez le `sh -c '...GH_TOKEN=$(cat ...)...'` en ligne par :

```sh
exec env PATH=<...> spillway-agent-run claude --agent <role> ...
```

Ce que fait le lanceur :

- Il lit le fichier avec une commande interne du shell ; il refuse avec le code de sortie **78** et un
  message sur stderr (`spillway-agent-run: token file not found: ... (agent not started)`) si le fichier est
  absent, n'est pas un fichier ordinaire, est illisible, vide, lisible par le groupe ou les autres, ou n'est
  pas un jeton « fine-grained ». L'agent ne démarre jamais avec les identifiants de l'opérateur.
- Environnement du processus lancé : `GH_TOKEN` défini ; `SSH_AUTH_SOCK`, `GITHUB_TOKEN`,
  `GH_ENTERPRISE_TOKEN`, `GITHUB_ENTERPRISE_TOKEN` retirés.
- Git : toutes les aides d'identification de la configuration de l'utilisateur sont annulées pour lui, et
  HTTPS vers github.com répond avec `GH_TOKEN`. Les autres serveurs ne reçoivent aucun identifiant. Git et
  ssh n'ouvrent jamais de fenêtre d'identification (`GIT_ASKPASS` vide, `SSH_ASKPASS` retiré,
  `SSH_ASKPASS_REQUIRE=never`, `GIT_TERMINAL_PROMPT=0`) : la commande échoue à la place.
- Code de sortie 64 pour une erreur d'usage ; sinon, celui de l'agent.

## Renouveler le jeton (à l'expiration)

1. Sur GitHub, créez le nouveau jeton « fine-grained » avec les **mêmes** permissions et dépôts (ou
   « Regenerate » sur l'existant).
2. Écrivez-le sans affichage, historique ni presse-papiers, de façon atomique :

   ```bash
   ( umask 077; IFS= read -rs -p 'token: ' t && echo \
     && printf '%s\n' "$t" >~/.config/agents-github/readonly.token.new \
     && mv ~/.config/agents-github/readonly.token.new ~/.config/agents-github/readonly.token )
   ```

3. Redémarrez les onglets des agents : un agent en marche garde l'ancien jeton dans son environnement.
4. Révoquez l'ancien jeton sur GitHub (si vous ne l'avez pas régénéré), puis faites les vérifications
   ci-dessous.

## Vérifier

Depuis une session d'agent (lancée avec `spillway-agent-run`), sur le poste :

```bash
gh auth status                       # account via GH_TOKEN, token github_pat_****
gh pr list -R <owner>/Spillway       # succeeds
gh api -X POST repos/<owner>/Spillway/labels -f name=test-jeton-ro --silent
# expected: Resource not accessible by personal access token (HTTP 403)
# if it succeeds: delete the label (from your own session) and stop, the token is wrong
git push --dry-run https://github.com/<owner>/Spillway.git HEAD:refs/heads/ro-check
# expected: 403 / "Permission ... denied"
ssh-add -l                           # expected: "Could not open a connection to your authentication agent"
```

N'utilisez **pas** `gh api repos/<repo> --jq .permissions` comme preuve : il montre le rôle de l'opérateur
sur le dépôt, pas les droits du jeton.

Le refus par défaut, depuis un shell normal :

```bash
mv ~/.config/agents-github/readonly.token{,.off}
spillway-agent-run claude; echo "exit=$?"    # message, exit=78, no session
mv ~/.config/agents-github/readonly.token{.off,}
```

Sur le serveur (`spillway-agent`), aucun jeton GitHub ne doit exister :

```bash
ssh dev-server-1 'env | grep -cE "^(GH|GITHUB)_TOKEN="; command -v gh; ls ~/.config/gh 2>&1; git config --global --get-regexp "^credential" ; repo-add --list'
```

## Limites (à lire avant de s'y fier)

Le lanceur empêche les agents d'**utiliser** par accident les identifiants de l'opérateur. Il n'empêche pas
un modèle hostile d'aller les **chercher**, car sur le poste les agents tournent sous l'utilisateur Unix de
l'opérateur :

- `gh` garde son jeton dans le trousseau (ou dans `~/.config/gh/hosts.yml` avec `--insecure-storage`) : tout
  processus de l'utilisateur peut lire les deux. Vérifiez avec `gh auth status` (depuis votre propre shell)
  qu'il dit `(keyring)`, jamais un fichier.
- Les clés SSH de `~/.ssh` sans phrase de passe fonctionnent sans l'agent SSH : donnez une phrase de passe à
  chaque clé, pour que retirer `SSH_AUTH_SOCK` retire vraiment le push par SSH.
- Une telle clé ne peut pas signer les commits d'un agent sans terminal (`gpg.format = ssh`) : rien ne peut
  demander sa phrase de passe, donc `git commit` échoue. Désactivez `commit.gpgsign` dans les dépôts des
  agents et signez vous-même, plutôt que d'utiliser une clé sans phrase de passe.
- `/proc/<pid>/environ` des autres processus de l'opérateur est lisible par les agents.

Une vraie isolation demande un utilisateur Unix séparé, ou un conteneur par agent avec seulement son
worktree et le fichier du jeton (prévu pour le serveur). La sortie des modèles n'est pas fiable : gardez le
jeton en lecture seule, limité aux dépôts qui en ont besoin, et de courte durée.
<!-- translates: c7c854fac9903673bee2c9e42e304924c096ab77 -->
