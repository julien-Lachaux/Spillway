# Environnements

[English](../../en/guide/environments.md)

Les machines qui portent vos ateliers et vos runs.

## Ajouter une machine

Ce poste est toujours dans la liste, sous le nom `local`. Pour un serveur, choisissez **Ajouter un
environnement** :

1. Donnez un nom (lettres minuscules, chiffres et `-`) et une adresse, `utilisateur@serveur`. Un port
   ou un fichier de clé se règle dans `~/.ssh/config`.
2. Choisissez **Tester la connexion**. Spillway affiche l'empreinte de la clé d'hôte de la machine.
3. Comparez-la à celle que donne la machine, puis confirmez :

   ```bash
   ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub
   ```

La connexion passe par une clé SSH ; aucun mot de passe n'est jamais demandé. La machine doit d'abord
avoir [`spillway-env`](../install.md).

## Rôles

| Rôle | Ce qu'il fait |
| --- | --- |
| **Sensei** | ce poste : il porte l'interface et le jeton GitHub |
| **Dev** | porte des ateliers et leurs agents |
| **Runner** | exécute les runs envoyés par les autres |
| **Orchestrateur** | peut porter l'orchestrateur d'un projet |

Un environnement peut en avoir plusieurs. **Modifier les rôles**, sur la page d'un environnement, les remplace.

## Limites et alertes

- **Configuration > Limites** fixe combien d'ateliers un environnement porte à la fois, et combien de
  runs un runner exécute. Un environnement distant applique lui-même la demande, sous le plafond fixé
  par root.
- **Configuration > Seuils d'alerte** dit à partir de quel usage du CPU ou de la mémoire une alerte
  s'affiche. Rien n'est bloqué.

## Machine injoignable

Spillway abandonne après 10 secondes, affiche les dernières données connues avec leur heure, et ne
propose aucune action tant que la machine ne répond pas. Voir le
[dépannage](troubleshooting.md#un-environnement).

## Retirer une machine

**Retirer l'environnement** la fait oublier par ce poste. Rien n'est effacé sur la machine.

Les commandes sont dans [environnements et ateliers](../environments.md).
<!-- translates: 03b049da1c07181f4c6683fb6af75e16b9ea0e32 -->
