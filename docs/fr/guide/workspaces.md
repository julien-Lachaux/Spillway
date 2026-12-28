# Ateliers

[English](../../en/guide/workspaces.md)

Une branche, son application lancée et son adresse. Dans le code et les commandes, un atelier s'appelle
`workspace`.

## Créer un atelier

Choisissez **Nouvel atelier** (touche `n`), puis un projet, une branche et un environnement. Spillway
prépare le dossier de travail, lance la commande de démarrage du projet et attend que l'adresse
réponde. Cela peut prendre plusieurs minutes.

Un projet qui ne déclare aucune commande de démarrage n'a qu'un dossier de travail, sans adresse.

## Commandes à approuver

Les commandes de démarrage et d'arrêt viennent du dépôt : un environnement ne les lance donc qu'une fois
que vous les y avez approuvées. **Commandes à approuver** liste ce qui attend ; ouvrez cette page depuis
**À traiter** ou depuis la fiche d'un atelier. Elle montre chaque commande, les fichiers qu'elle couvre et ce
qui a changé depuis votre dernier accord.

Lisez les commandes et les fichiers, puis approuvez une commande ou toutes. Votre accord couvre la commande
exacte et le contenu des fichiers qu'elle nomme. Si l'un d'eux change, la commande ne se lance plus avant un
nouvel accord. Un fichier qu'une commande lit sans le nommer doit être déclaré par le projet :
[ce que couvre une approbation](../spillway-env.md#approbation-des-commandes-du-projet).

Sur un environnement distant, l'application demande la phrase secrète de votre clé opérateur, une fois par
lot : [la clé opérateur](../desktop.md#approuver-des-commandes). Sur ce poste, aucune clé n'est demandée : un accord
n'arrête donc pas un agent qui tourne sous votre compte.

## Le redémarrer

**Redémarrer**, sur la fiche de l'atelier, relance sa commande de démarrage : par exemple après une
modification à la main, quand l'application ne lit ses fichiers qu'à son démarrage. L'adresse peut cesser de
répondre pendant ce temps. Vos fichiers ne changent pas.

## Quand le démarrage échoue

La fiche de l'atelier s'ouvre sur **Journaux**. Corrigez la cause, puis choisissez **Relancer le
démarrage**. Un atelier arrêté ou en échec compte dans la limite tant qu'il n'est pas supprimé.

## Supprimer un atelier

**Supprimer** demande un appui long, puis une confirmation ; au clavier, maintenez Entrée ou Espace.
L'application, ses volumes et le dossier de travail sont supprimés. La branche reste.

Spillway refuse s'il reste du travail non commité, ou si un agent est à l'œuvre. Commitez dans
l'atelier, ou arrêtez la tâche de l'agent, puis recommencez.

**Restes sans application** liste ce qui n'a plus d'atelier : un dossier de travail, une adresse.
<!-- translates: 265cb6313876b06cf7ef554935c7a1fb2495bfd9 -->
