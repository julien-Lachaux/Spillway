# Groupes

[English](../../en/guide/groups.md)

Un groupe réunit les projets (dépôts) d'un même produit, par exemple un site, son API et une
bibliothèque. Il est facultatif et n'a qu'un niveau : un groupe contient des projets, jamais d'autres
groupes.

## Créer un groupe

Dans **Groupes**, choisissez **Nouveau groupe**, puis donnez un nom, une description et, si vous le
voulez, un contexte partagé. Le groupe est enregistré sur chaque environnement qui a le rôle `dev`. Celui qui ne
répond pas est indiqué **Absent** sur la page du groupe : choisissez **Modifier** et enregistrez de
nouveau quand il est revenu.

Le nom ne se change pas depuis l'application, car les dossiers des projets le portent.

## Mettre un projet dans un groupe

Sur la page du projet, choisissez **Changer** à côté de son groupe. Le clone est déplacé sur chaque
environnement : c'est donc refusé tant que le projet a des ateliers, qu'un orchestrateur le gère, ou qu'un
environnement ne répond pas. Ses commandes sont ensuite
[à approuver de nouveau](workspaces.md#commandes-à-approuver).

## Contexte partagé

Le contexte partagé est un dépôt GitHub pour ce que les projets ont en commun : décisions, contrats entre
dépôts, consignes pour les agents. Spillway le clone dans le dossier du groupe. La commande de démarrage de
chaque projet peut le monter en lecture seule dans ses ateliers
([comment](../spillway-env.md#workspaces)).

1. Sur la page du groupe, choisissez **Cloner** pour un environnement.
2. Si GitHub refuse, l'application affiche une clé de déploiement. Ajoutez-la au dépôt du contexte
   **sans** le droit d'écriture, puis choisissez **Clé ajoutée, cloner**.
3. Choisissez **Mettre à jour** pour récupérer les changements suivants : rien ne le fait tout seul.

Quiconque peut écrire dans ce dépôt influence tous les projets du groupe : relisez ses modifications.

## Quand les environnements diffèrent

**Différent selon les environnements** veut dire qu'ils n'ont pas la même description ou le même contexte.
Rien n'est synchronisé tant que vous n'avez pas choisi **Choisir la bonne version**. Si vous n'êtes pas à
l'origine de l'écart, cherchez qui a changé le fichier du groupe : les agents peuvent y écrire.

Changer de contexte supprime son ancien clone. C'est refusé tant que le groupe a des ateliers, ou quand le
clone contient un travail absent de son dépôt.
<!-- translates: 5e59491467c9276c760c95003dba2f42b2abe153 -->
