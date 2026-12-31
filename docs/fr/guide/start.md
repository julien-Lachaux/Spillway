# Démarrer

[English](../../en/guide/start.md)

Du premier lancement au premier atelier.

## Ce qu'il faut faire, dans l'ordre

1. Ajouter un [environnement](environments.md) : ce poste, ou un serveur joignable en SSH.
2. [Configurer GitHub](github.md) : créer votre app, puis lier votre compte.
3. Créer un projet, ou lier un dépôt existant.

L'application vous guide dans ces étapes à son premier lancement (**Premiers pas**). Chacune peut être
passée et reprise plus tard depuis **Aperçu**.

## Avant de commencer

L'application appelle des programmes de ce poste, qui doivent être dans son `PATH` :

| Pour | Programmes |
| --- | --- |
| un environnement distant | `ssh`, `ssh-keygen` |
| GitHub | `curl`, et le trousseau du système ([sous Linux](#le-trousseau-sous-linux), `secret-tool` et un trousseau) |
| adopter Spillway dans un dépôt | `git`, `spillway-project` |

Pour porter des ateliers sur ce poste, il lui faut aussi `spillway-env`, mis en place comme le décrit
[environnement local](../spillway-env.md#environnement-local).

### Le trousseau sous Linux

`secret-tool` (paquet `libsecret` sous Fedora, `libsecret-tools` sous Debian et Ubuntu) ne fait que parler
à un trousseau : un programme qui garde les secrets de votre session, par l'interface Secret Service. GNOME
Keyring (`gnome-keyring`) en est un ; les versions récentes de KWallet, sous KDE, en sont un autre. Sans
trousseau, la liaison avec GitHub s'arrête avant de demander un code.

La connexion graphique le déverrouille. Dans une session ouverte autrement, par exemple avec
`machinectl shell` ou en SSH, il reste verrouillé. Avec GNOME Keyring, déverrouillez-le alors avec son mot
de passe, ou avec un nouveau si ce compte n'a jamais eu de trousseau :

```bash
IFS= read -rsp 'Password: ' p; echo
printf '%s' "$p" | gnome-keyring-daemon --replace --unlock --components=secrets; unset p
```

## Créer ou lier un projet

Un projet est un dépôt GitHub avec un dossier `.spillway/`. Dans **Projets**, choisissez **Créer un
projet** ou **Lier un dépôt existant**, puis un environnement qui a le rôle `dev`. Spillway passe
ensuite par quatre étapes :

1. **Adoption de Spillway** : il ajoute le dossier `.spillway/` à la branche par défaut, s'il manque.
2. **Clé de déploiement** : l'environnement fabrique une clé, que vous
   [ajoutez sur GitHub](repository.md#ajouter-la-clé-de-déploiement).
3. **Clonage sur l'environnement**.
4. **Premier atelier** : un premier atelier. Si vous avez laissé sa commande de démarrage à décider plus
   tard, le déploiement se termine sans lui : choisissez **Compléter la définition**, fusionnez la pull
   request, puis choisissez **Déployer sur un environnement** sur la page du projet : le premier atelier démarre.

Le projet va ensuite à l'orchestrateur choisi dans **Configuration > Orchestrateur**, celui de ce poste
par défaut. Si celui de ce poste ne tourne pas, choisissez **Démarrer l'orchestrateur et lui confier le
projet**. Si autre chose l'empêche, le déploiement reste terminé : l'application dit pourquoi et propose
**Confier à nouveau à l'orchestrateur**. Une fois cet écran quitté, la page du projet montre
[ce qui manque](tasks.md#ce-quil-faut-à-une-tâche), avec **Confier**.

Une étape en échec se relance seule : les étapes terminées sont gardées. Un déploiement interrompu
apparaît dans **Déploiements incomplets**, où il se reprend ou s'abandonne.

L'adoption télécharge la release de Spillway que le projet épingle : elle échoue donc tant qu'aucune
release n'est publiée.

## Décrire le projet

Pour un nouveau projet, une fois les vérifications passées, **Décrire le projet** vous guide jusqu'à sa
définition, `.spillway/project.toml`. Rien n'est créé sur GitHub avant la dernière étape.

1. **Votre idée** : quelques lignes sur ce que fait le projet, pour qui, et ce que vous avez déjà choisi.
   Elles sont commitées dans `.spillway/starting-prompt.md` : une ligne qui ressemble à un secret bloque la
   suite.
2. **Prompt pour le modèle** : copiez le prompt et votre texte, et donnez-les au modèle de votre choix.
   Spillway n'appelle aucun modèle ici. Pour du code privé, choisissez un modèle qui ne garde pas les
   prompts.
3. **Réponse du modèle** : collez la réponse. Si elle n'est pas valide, copiez le message de correction,
   renvoyez-le au modèle et collez sa nouvelle réponse.
4. **Points à décider** : répondez à ce que le modèle ne pouvait pas savoir, ou décidez plus tard. La
   réponse à une question du modèle est ajoutée à la fin de votre texte. Une commande s'écrit sur une ligne
   et tourne sans shell : `&&`, `|` ou `$VAR` vont dans un script du projet.
5. **Agents déduits** : les agents actifs et pourquoi, et les commandes que le projet déclare. Aucune n'a
   été lancée ; la première exécution de chacune demande votre accord. **Créer le dépôt** le crée.

**Passer, je le ferai plus tard** crée le dépôt sans définition. **Quitter et reprendre plus tard** garde la
description sur ce poste ; **Projets** la liste, pour la reprendre ou l'abandonner.

La page d'un projet dit quand sa définition manque ou garde des points à décider, et mène aux mêmes
étapes. La définition change alors par une pull request, que vous relisez et fusionnez.

## Et ensuite

Pour confier un travail à un agent, créez une [tâche](tasks.md) : elle a son propre
[atelier](workspaces.md), où un seul agent travaille à la fois.
<!-- translates: 0f8ae698d5fe65b471e50010d568f5c2ae8d1ff5 -->
