# Tâches

[English](../../en/guide/tasks.md)

Une tâche confie un travail à un agent, sur une branche et un atelier dédiés.

## Ce qu'il faut à une tâche

**Nouvelle tâche** et la page du projet listent ce qui manque, avec de quoi le faire :

- un orchestrateur qui tourne et gère le projet : **Démarrer** pour celui de ce poste, puis **Confier**
  pour lui donner le projet ;
- un environnement du projet avec le rôle `dev`, une place libre et un
  [fournisseur](../spillway-env.md#agents) configuré ;
- un projet dont les agents peuvent y tourner : un projet neuf est en mode Standard, et sa première tâche vous
  attend tant que vous n'avez pas [déclaré son dépôt fiable ou changé le mode](repository.md#changer-le-mode-des-agents) ;
- la [matrice des modèles](../model-routing.md), qui dit quels modèles chaque niveau peut utiliser ;
- de quoi lancer les tests, seulement si le projet en déclare : un runner ou, sur ce poste sans runner,
  [un conteneur](../spillway-env.md#les-tests-sans-runner), avec une image que le projet déclare. Sans l'un ni
  l'autre, ses tâches attendent avant la relecture.

Une tâche du niveau le plus haut ne tourne jamais en mode Standard sur une machine partagée, ce qu'est ce
poste, même pour un dépôt fiable : utilisez le mode Sandbox ou Conteneur.

L'orchestrateur de ce poste tourne tant que Spillway est ouvert, fenêtre réduite comprise. Il s'arrête quand
vous quittez Spillway, ou avec **Arrêter** dans **Orchestrateur**, et n'est pas relancé tout seul. Si un
agent travaille sur ce poste quand vous quittez, Spillway demande s'il faut le laisser finir ou l'arrêter : sa
tâche reprend alors au prochain démarrage, avec une nouvelle tentative. Avec **Arrêter**, les agents au travail
finissent leur session, et leur travail est repris au prochain démarrage. L'orchestrateur que vous avez
lancé dans un terminal ou comme service est montré aussi, et s'arrête là où vous l'avez lancé.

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
| validation de l'opérateur | valider le niveau le plus haut avec **Valider le niveau 5**, ou choisir **Passer au niveau 4** ; un orchestrateur distant demande votre clé opérateur |
| aucun environnement, limite atteinte | libérer une place, ou relever la limite |
| aucun modèle | attendre les quotas, ou compléter la matrice |
| une décision de l'opérateur | lire le journal de la tâche : quelque chose a été refusé |
| environnement injoignable | rétablir la machine ; la tâche n'est pas lancée ailleurs |
| la publication | choisir **Publier…**, vérifier le récapitulatif, puis **Publier** |

## Publier

**Publier** envoie le commit relu sur GitHub depuis ce poste et ouvre une pull request. Spillway ne la fusionne
jamais : relisez-la et fusionnez-la sur GitHub.

| La page dit | Quoi faire |
| --- | --- |
| La branche a changé depuis la relecture | **Demander une nouvelle relecture** |
| Le contrôle avant envoi du dépôt a échoué | corriger dans l'atelier, puis demander une nouvelle relecture |
| Le contrôle avant envoi n'a pas pu tourner | lire le détail : ce poste n'a pas pu installer la version de Spillway que le projet utilise. Puis **Réessayer** |
| Un autre commit a été relu | **Relire le récapitulatif**, puis publier |
| La clé SSH de ce poste est protégée | **Saisir la phrase secrète** : elle reste en mémoire jusqu'à la fermeture de l'application |
| GitHub est injoignable | **Réessayer** plus tard |
| Votre app n'a pas la permission | [corriger l'app](github.md), puis **Réessayer** |
| Pull request fermée sans fusion | la rouvrir sur GitHub, ou **Marquer comme terminée** |

## Arrêter ou relancer

**Arrêter la tâche** met fin à la session de l'agent et garde l'atelier. **Relancer la tâche** fait une
nouvelle tentative.
<<<<<<< HEAD

## Fournisseurs de modèles

Un fournisseur passe par trois états, que montre « Configuration > Fournisseurs de modèles » :

- **installé** : son programme est sur l'environnement ;
- **connecté** : sa commande de test répond, donc le compte ou la clé de l'outil est accepté ;
- **déclaré à Spillway** : il est dans le `providers.toml` de l'environnement, avec la commande à lancer. Seul un
  fournisseur déclaré reçoit des tâches. Se connecter à un outil dans un terminal ne le déclare pas.

La page liste les fournisseurs déclarés, et les outils connus qu'elle trouve sans qu'ils soient déclarés. « Ajouter un
fournisseur » part d'un outil connu (Claude Code, OpenCode avec NVIDIA ou avec Gemini) ou de toute autre commande. Ces
points de départ ne sont que dans la fenêtre : les programmes de Spillway ne nomment aucun outil.

- **Avant toute écriture**, la commande, le test et les lignes exactes du fichier sont montrés.
- **Ce que l'agent peut faire** en mode standard, où rien ne l'isole du compte :
  - Claude Code reçoit une commande limitée : il lit et modifie les fichiers de l'atelier, lit l'historique Git, et lance
    `git add` et `git commit`. Tout le reste est refusé, y compris les tests du projet : Spillway les lance après
    l'agent. Cela évite les erreurs, ce n'est pas un mur : un commit lance les hooks Git du projet. Tous les rôles ont la
    même commande, donc un relecteur pourrait aussi modifier un fichier.
  - OpenCode lance n'importe quelle commande sans demander (`--auto`). Il n'a pas d'option pour le limiter, seulement
    son propre fichier de configuration, que celui d'un projet peut assouplir.
  - Pour en donner plus, changez la commande. La fenêtre prévient quand l'agent peut tout lancer. Une
    [sandbox ou un conteneur](../projects.md#mode-des-agents) limite n'importe quel outil, et l'agent y est libre.
- **Le nom** du fournisseur est celui de [`routing.toml`](../model-routing.md#le-fichier). La page signale un modèle dont le
  fournisseur n'est déclaré nulle part, et un fournisseur sans modèle.
- **La clé** ne sert qu'aux agents en sandbox ou en conteneur. Sur le poste, la fenêtre l'envoie à `spillway-env`, qui
  l'écrit dans un fichier que seul le compte peut lire. L'agent la reçoit dans la variable que vous nommez, et peut donc
  la lire : prenez une clé limitée, que vous pouvez révoquer. En mode standard, l'outil utilise sa propre connexion.
- **Sur un environnement distant**, le fichier est à root. La fenêtre donne les lignes à coller et la commande qui
  enregistre la clé, puis vérifie le résultat. Elle ne demande jamais la clé.

Le test tourne hors de la sandbox : il ne prouve pas que l'outil y marche.
<!-- translates: db56f4a6e40341eb680c775e1b286c4b6d137551 -->
=======
<!-- translates: 4b280cb964fe88cff13741ed352b36ea1e2dc0fe -->
>>>>>>> origin/claude/project-thread-ef14up
