# Configurer GitHub

[English](../../en/guide/github.md)

À faire une fois par poste.

## Créer votre app

Spillway passe par une GitHub App que vous créez. Aucune n'est livrée avec Spillway : la vôtre
n'appartient qu'à vous, et personne d'autre n'atteint vos dépôts par elle.

1. Dans **Configuration > GitHub**, choisissez **Ouvrir le formulaire GitHub**. Le formulaire s'ouvre
   dans votre navigateur, déjà rempli.
2. Donnez à l'app un nom libre sur GitHub, de 34 caractères au plus.
3. Cochez **Enable Device Flow**, que le lien ne peut pas cocher pour vous.
4. Laissez **Expire user authorization tokens** coché : Spillway refuse les jetons qui n'expirent
   jamais.
5. Choisissez **Create GitHub App**.

Pour créer ou déployer des projets dans une organisation, créez l'app dans les réglages de cette
organisation.

## Installer l'app sur vos dépôts

Une app ne voit que les dépôts où elle est installée. Sur sa page, ouvrez **Install App** et choisissez
tous les dépôts, ou seulement certains : dans ce cas, chaque nouveau projet demande
d'[ajouter son dépôt](repository.md#donner-accès-à-lapp).

## Enregistrer le Client ID

Copiez dans l'application le **Client ID** de la page **General** de l'app. Ce n'est ni l'App ID ni un
secret. Il est enregistré sur ce poste.

## Lier votre compte

Choisissez **Lier un compte GitHub**, puis **Lier un compte**. L'application affiche un code et la page
où le saisir. Les jetons restent dans le trousseau de ce poste et ne sont jamais affichés.

**Délier le compte GitHub** les efface de ce poste. Pour retirer aussi l'accès sur GitHub :
**Settings > Applications > Authorized GitHub Apps > Revoke**.

## Permissions demandées

| Permission | Accès | Sert à |
| --- | --- | --- |
| Metadata | Lecture | lister et lire les dépôts |
| Contents | Lecture | savoir si `.spillway/` existe |
| Repository creation | Lecture et écriture | créer un dépôt |
| Pull requests | Lecture et écriture | ouvrir une pull request, lire son état |

Laissez **Administration** sur **No access** : elle permettrait aussi de supprimer vos dépôts.

Après un changement des permissions de l'app, acceptez-les dans **Settings > Applications > Installed
GitHub Apps > Configure**.

Les mêmes étapes en ligne de commande sont dans
[créer et déployer un projet](../projects.md#votre-github-app-une-fois).
<!-- translates: a4887bf1831863b91dadd83faa874c45fe993de2 -->
