# Régler un dépôt

[English](../../en/guide/repository.md)

Quatre réglages par projet, sur GitHub.

## Donner accès à l'app

Il n'y a rien à faire si [votre app](github.md#installer-lapp-sur-vos-dépôts) est installée sur tous vos
dépôts. Sinon, ajoutez le dépôt dans **Settings > Applications > Installed GitHub Apps > Configure >
Repository access**.

Votre compte doit aussi administrer le dépôt : GitHub l'exige pour ajouter une clé de déploiement.

## Ajouter la clé de déploiement

Chaque environnement a sa propre clé pour chaque dépôt. Elle n'ouvre que ce dépôt, et votre jeton
GitHub ne quitte jamais ce poste.

1. Au déploiement, l'application affiche la clé. Choisissez **Copier la clé et ouvrir GitHub**.
2. Sur la page GitHub, collez le titre et la clé, et cochez **Allow write access**.
3. Revenez : l'application voit la clé une fois ajoutée, et le déploiement reprend tout seul.

GitHub ne permet pas de changer ensuite l'accès d'une clé. Si vous avez oublié **Allow write access**,
supprimez la clé et ajoutez-la de nouveau.

## Importer les règles

Les règles (*rulesets*) que le projet attend sont comparées à celles de GitHub, sur la fiche du projet.

1. Spillway enregistre un fichier par règle manquante. Dans **Settings > Rules > Rulesets**, choisissez **New
   ruleset > Import a ruleset**, une fois par fichier.
2. Ouvrez chaque règle désactivée et passez-la sur **Active**.
3. Corrigez dans les autres ce que l'application liste.

GitHub ne propose pas de règles sur un dépôt privé d'un compte gratuit : continuez sans elles.

## Choisir la branche par défaut

Les pull requests partent vers la branche par défaut. Quand ce n'est pas celle que le projet attend, ouvrez
**Settings > General > Default branch**, cliquez sur les deux flèches, puis choisissez la branche attendue et
**Update**.

## Vérifier ou remplacer une clé

Sur la fiche d'un projet, **Tester** demande à l'environnement si GitHub accepte sa clé.

Pour remplacer une clé, utilisez la commande affichée à cet endroit, puis ajoutez la nouvelle clé sur
GitHub et supprimez l'ancienne :

```bash
spillway project key acme/demo --env dev-server-1 --rotate
```

## Choisir les revues exigées

**Revues exigées**, sur la fiche d'un projet, nomme les deux jobs de sa CI qui doivent réussir avant une
fusion : la revue de la pull request, et la revue de sécurité. **Choisir** liste les jobs de
`.github/workflows` et ouvre une pull request avec votre choix. Une fois qu'elle est fusionnée, mettez aussi à
jour la règle sur GitHub : elle exige encore les anciens noms.

Un job qui ne peut pas être exigé est listé avec la raison. Une autre CI que GitHub Actions n'est pas lue :
[nommez ses deux contrôles à la main](../desktop.md#mettre-en-place-depuis-la-fenêtre).

## Changer le mode des agents

**Mode des agents**, sur la fiche d'un projet, dit comment ses agents sont isolés :

| Mode | Où tourne un agent |
| --- | --- |
| Standard | le compte de l'environnement, partagé avec les autres agents |
| Sandbox | un bac à sable du système, qui ne lui montre que son atelier |
| Conteneur | un conteneur à lui, avec son atelier seulement |

Un projet neuf est en mode Standard, et **aucun agent n'y tourne tant que vous n'avez pas déclaré le dépôt fiable**
sur l'environnement, depuis cette fiche ou [depuis celle de cet environnement](environments.md#déclarer-un-dépôt-fiable). Sans cette
confiance, choisissez **Sandbox** ou **Conteneur**. Une tâche de niveau 5 demande l'un des deux sur une machine
partagée, même pour un dépôt fiable. **Changer** ouvre une
pull request, et le mode change pour les prochaines sessions une fois que vous l'avez fusionnée. Dans ces
deux modes, la commande de démarrage du projet n'est pas lancée, et
[l'environnement doit être préparé](../spillway-env.md#agents-en-conteneur).
<!-- translates: 5924a84d825bd3a6b9d72b1bf0abd2c43a9f2f12 -->
