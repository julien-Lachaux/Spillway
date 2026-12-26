# Environments

[Français](../../fr/guide/environments.md)

The machines that hold your workspaces and runs.

## Add a machine

This computer is always listed, under the name `local`. For a server, choose **Ajouter un
environnement**:

1. Give a name (lowercase letters, digits and `-`) and an address, `user@server`. A port or a key file
   is set in `~/.ssh/config`.
2. Choose **Tester la connexion**. Spillway shows the fingerprint of the machine's host key.
3. Compare it with the one the machine prints, then confirm:

   ```bash
   ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub
   ```

The connection uses an SSH key; no password is ever asked. The machine needs
[`spillway-env`](../install.md) first.

## Roles

| Role | What it does |
| --- | --- |
| **Sensei** | this computer: it holds the interface and the GitHub token |
| **Dev** | holds workspaces and their agents |
| **Runner** | executes the runs sent by the others |
| **Orchestrateur** | can hold the orchestrator of a project |

An environment can have several. **Modifier les rôles**, on the page of an environment, replaces them.

## Limits and alerts

- **Configuration > Limites** sets how many workspaces an environment holds at once, and how many runs
  a runner executes. A remote environment applies the request itself, under the ceiling set by root.
- **Configuration > Seuils d'alerte** says from which CPU or memory use an alert is shown. It blocks
  nothing.

## Unreachable machine

Spillway gives up after 10 seconds, shows the last known data with its time, and offers no action
until the machine answers again. See [troubleshooting](troubleshooting.md#an-environment).

## Remove a machine

**Retirer l'environnement** makes this computer forget it. Nothing is erased on the machine.

The commands are in [environments and workspaces](../environments.md).
