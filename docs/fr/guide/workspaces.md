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
que vous les y avez approuvées. Sur cet environnement, la première commande les affiche, la seconde les
approuve :

```bash
spillway-env project approve <project> --actor operator
spillway-env project approve <project> --actor operator --fingerprint <fingerprint>
```

Lisez les commandes et les fichiers avant d'approuver. Votre accord couvre la commande exacte et le
contenu des fichiers qu'elle nomme. Si l'un d'eux change, la commande ne se lance plus avant un nouvel
accord. Un fichier qu'une commande lit sans le nommer doit être déclaré par le projet :
[ce que couvre une approbation](../spillway-env.md#approbation-des-commandes-du-projet).

## Quand le démarrage échoue

La fiche de l'atelier s'ouvre sur **Journaux**. Corrigez la cause, puis choisissez **Relancer le
démarrage**. Un atelier arrêté ou en échec compte dans la limite tant qu'il n'est pas supprimé.

## Supprimer un atelier

**Supprimer** demande un appui long, puis une confirmation ; au clavier, maintenez Entrée ou Espace.
L'application, ses volumes et le dossier de travail sont supprimés. La branche reste.

Spillway refuse s'il reste du travail non commité, ou si un agent est à l'œuvre. Commitez dans
l'atelier, ou arrêtez la tâche de l'agent, puis recommencez.

**Restes sans application** liste ce qui n'a plus d'atelier : un dossier de travail, une adresse.
<!-- translates: b9aa731d9091adedaf099a49b615a34b15b48256 -->
