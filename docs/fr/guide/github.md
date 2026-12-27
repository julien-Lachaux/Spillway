# Configurer GitHub

[English](../../en/guide/github.md)

À faire une fois par poste, en quatre étapes. **Configurer GitHub**, au premier lancement ou dans
**Configuration > GitHub**, vous guide sur toute la fenêtre : l'application ouvre la bonne page de
GitHub, montre où cliquer et vérifie chaque étape. Quittez quand vous voulez : **Reprendre la
configuration** continue à la première étape non vérifiée.

## Créer votre app

Spillway passe par une GitHub App que vous créez. Aucune n'est livrée avec Spillway : la vôtre
n'appartient qu'à vous, et personne d'autre n'atteint vos dépôts par elle.

1. Choisissez **Ouvrir le formulaire**. Il s'ouvre dans votre navigateur, déjà rempli.
2. Donnez à l'app un nom libre sur GitHub, de 34 caractères au plus.
3. Cochez **Enable Device Flow**, que le lien ne peut pas cocher pour vous.
4. Laissez **Expire user authorization tokens** coché : Spillway refuse les jetons qui n'expirent
   jamais.
5. Choisissez **Create GitHub App**, puis **J'ai créé l'app** dans l'application.

Pour créer ou déployer des projets dans une organisation, créez l'app dans les réglages de cette
organisation.

## Enregistrer le Client ID

Copiez dans l'application le **Client ID** de la page **General** de l'app, puis choisissez
**Vérifier** : l'application demande à GitHub s'il connaît l'app et si son Device Flow est activé. Le
Client ID n'est ni l'App ID ni un secret. Il est enregistré sur ce poste.

## Lier votre compte

Choisissez **Copier le code et ouvrir GitHub**, collez-y le code et autorisez votre app. Les jetons
restent dans le trousseau de ce poste et ne sont jamais affichés.

**Vérifier le lien**, dans **Configuration > GitHub**, demande à GitHub si le lien fonctionne encore et
dit quand il a été vérifié. **Non vérifié** veut dire que GitHub n'a pas pu être interrogé : le lien est
peut-être bon. **Refusé par GitHub** veut dire qu'il ne fonctionne plus : déliez le compte, puis liez-le
à nouveau.

**Délier le compte GitHub** les efface de ce poste. Pour retirer aussi l'accès sur GitHub :
**Settings > Applications > Authorized GitHub Apps > Revoke**.

## Installer l'app sur vos dépôts

Une app ne voit que les dépôts où elle est installée. Choisissez **Ouvrir vos apps**, puis sur GitHub
**Edit** à côté de votre app, **Install App** et **Install**. Choisissez tous les dépôts, ou seulement
certains : dans ce cas, chaque nouveau projet demande
d'[ajouter son dépôt](repository.md#donner-accès-à-lapp).

L'application voit l'installation toute seule, et dit quelle permission manque s'il en manque une. Elle
arrête de regarder au bout de 15 minutes : **Vérifier à nouveau** relance l'attente.

## La clé SSH de ce poste

Git montre cette clé à GitHub quand Spillway envoie des commits depuis ce poste. Les vérifications faites avant
la création d'un projet la cherchent, et vous guident s'il manque quelque chose :

1. **Créer la clé** la fabrique, avec une phrase secrète de votre choix. Gardez cette phrase dans votre
   gestionnaire de mots de passe : Spillway ne l'enregistre pas.
2. **Copier la clé et ouvrir GitHub** ouvre la page où la coller, comme **Authentication Key** de votre compte.
3. **J'ai ajouté la clé, vérifier** la teste.

Une clé existante n'est jamais remplacée. Avec une phrase secrète, l'application la demande une fois, au
premier accès à GitHub qui en a besoin (une vérification, une publication, une pull request qui change la
définition), puis reprend ce que vous aviez demandé. Elle l'oublie à sa fermeture. **Sans phrase secrète, tout programme lancé sous votre
compte, agents compris, peut envoyer du code sur vos dépôts.**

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
<!-- translates: cb9fd9d82d25eb0ffdae3f7677d194b7b6653bf0 -->
