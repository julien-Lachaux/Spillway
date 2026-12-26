# Régler un dépôt

[English](../../en/guide/repository.md)

Deux réglages par projet, sur GitHub.

## Donner accès à l'app

Il n'y a rien à faire si [votre app](github.md#installer-lapp-sur-vos-dépôts) est installée sur tous vos
dépôts. Sinon, ajoutez le dépôt dans **Settings > Applications > Installed GitHub Apps > Configure >
Repository access**.

Votre compte doit aussi administrer le dépôt : GitHub l'exige pour ajouter une clé de déploiement.

## Ajouter la clé de déploiement

Chaque environnement a sa propre clé pour chaque dépôt. Elle n'ouvre que ce dépôt, et votre jeton
GitHub ne quitte jamais ce poste.

1. Au déploiement, l'application affiche la clé, son empreinte et la page GitHub.
2. Sur cette page, collez le titre et la clé, et cochez **Allow write access**.
3. Revenez et choisissez **J'ai ajouté la clé : vérifier**.

GitHub ne permet pas de changer ensuite l'accès d'une clé. Si vous avez oublié **Allow write access**,
supprimez la clé et ajoutez-la de nouveau.

## Vérifier ou remplacer une clé

Sur la fiche d'un projet, **Tester** demande à l'environnement si GitHub accepte sa clé.

Pour remplacer une clé, utilisez la commande affichée à cet endroit, puis ajoutez la nouvelle clé sur
GitHub et supprimez l'ancienne :

```bash
spillway project key acme/demo --env dev-server-1 --rotate
```
<!-- translates: 707a112fc8c0b048aec2eacb6fef9703f9ee2ba7 -->
