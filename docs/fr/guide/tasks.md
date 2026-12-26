# Tâches

[English](../../en/guide/tasks.md)

Une tâche confie un travail à un agent, sur une branche et un atelier dédiés.

## Ce qu'il faut à une tâche

- un orchestrateur qui tourne et gère le projet
  ([commandes](../orchestrator.md#commandes-du-client)) ;
- un environnement du projet avec le rôle `dev`, une place libre et un
  [fournisseur](../spillway-env.md#agents) configuré ;
- la [matrice des modèles](../model-routing.md), qui dit quels modèles chaque niveau peut utiliser.

**Restez présent pendant que des tâches tournent.** Tant que les approbations n'appartiennent pas à un
compte hors de portée des agents, un agent pourrait en fabriquer une.

## Créer une tâche

Choisissez **Nouvelle tâche** (touche `t`). Décrivez le résultat attendu, les contraintes et les tests à
écrire. Le niveau, de 1 à 5, fixe les modèles possibles. Le plus haut attend votre validation, sauf si
la matrice en dispense le projet ou l'agent.

## La suivre

1. L'agent travaille dans son atelier.
2. Les tests du projet tournent, s'il en déclare.
3. Deux autres agents relisent le code, puis la sécurité.
4. Le travail accepté attend d'être [publié](../orchestrator.md#publication) depuis ce poste.

Après deux échecs (tests rouges, relecture refusée), la tâche monte d'un niveau. Elle ne descend jamais.

| La tâche attend | Quoi faire |
| --- | --- |
| validation de l'opérateur | valider le niveau le plus haut avec **Valider le niveau 5** ; un orchestrateur distant demande votre clé opérateur |
| aucun environnement, limite atteinte | libérer une place, ou relever la limite |
| aucun modèle | attendre les quotas, ou compléter la matrice |
| une décision de l'opérateur | lire le journal de la tâche : quelque chose a été refusé |
| environnement injoignable | rétablir la machine ; la tâche n'est pas lancée ailleurs |
| la publication | lancer `spillway task publish` |

## Arrêter ou relancer

**Arrêter la tâche** met fin à la session de l'agent et garde l'atelier. **Relancer la tâche** fait une
nouvelle tentative.
<!-- translates: 10dfdd67eebe849977ce5aa39106412e85dc5632 -->
