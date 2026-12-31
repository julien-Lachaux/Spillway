# L'application de bureau

[English](../en/desktop.md)

La coque Tauri 2 (`crates/spillway/src-tauri`, paquet `spillway-desktop`) est une fenêtre qui affiche la vue
(`crates/spillway/ui`) et exécute les commandes de `spillway-ui-commands`
([spec](../../specs/spec-ui-data.md)). Les [releases](releases.md) la fournissent pour Linux et Windows,
sur x86_64 et ARM64 ; elle peut aussi être compilée depuis les sources.

Elle est son propre workspace Cargo, avec son propre `Cargo.lock` : elle a besoin de la webview du système,
que le workspace racine ne doit pas exiger. Rien de ce qui se lance à la racine ne la compile. Un test de
`spillway-ui-commands` vérifie sa liste de commandes, ses permissions, sa politique de sécurité de contenu et
sa version.

## Ce que peut faire la fenêtre

- Elle affiche la vue embarquée dans le binaire. Il n'y a ni serveur de développement, ni contenu distant, et
  elle ne peut ni naviguer ailleurs ni ouvrir une autre fenêtre.
- Elle peut appeler les commandes de l'interface et rien d'autre : `capabilities/main.json` liste une
  permission par commande. De Tauri lui-même, elle peut seulement déplacer, réduire, agrandir et fermer sa
  fenêtre, et changer son zoom.
- « Ouvrir » sur un workspace confie son adresse web au navigateur du poste (`xdg-open`, `open` ou
  `rundll32`, qui doit être dans le `PATH`). Tout autre lien vers une page web fait de même : il s'ouvre dans
  le navigateur, jamais dans la fenêtre. Seule une adresse web simple y va : `http` ou `https`, sans partie
  utilisateur (`https://github.com@autre.example`) qui cacherait le site. Une alerte du système dit quand un
  lien n'a pas pu être ouvert.

## Se repérer

- La fenêtre n'a pas de cadre du système : la barre du haut est sa barre de titre. Déplacez-la par ses zones
  vides, double-cliquez pour l'agrandir, et utilisez les trois boutons à son extrémité droite pour la réduire,
  l'agrandir ou la restaurer, et la fermer. Fermer se comporte comme avant : l'application peut rester dans la
  zone de notification.
- La barre latérale liste les sections, chacune avec ses touches. Tirez sa bordure droite pour la
  redimensionner, jusqu'à ne garder que les icônes ; un double-clic sur la bordure lui rend sa largeur habituelle.
  Avec le focus sur la bordure (`Tab`), les flèches la redimensionnent, `Début` ne garde que les icônes, `Fin`
  l'élargit au maximum, et `Entrée` bascule entre les icônes et la largeur d'avant. Au prochain lancement, vous
  la retrouvez comme vous l'avez laissée. Une fenêtre étroite démarre sur les icônes.
  Le bouton en haut à gauche du menu, ou `Ctrl B`, le masque complètement. Laissez la souris sur le bord gauche
  de la fenêtre et il revient par-dessus l'écran, puis repart quand la souris en sort ou avec `Échap` ; le même
  bouton le garde affiché. « Afficher le menu » le fait aussi revenir, avec `Tab` ou sur un écran sans souris.
  Les tâches sont un onglet d'« Orchestrateur » ; « Activité » s'atteint par la palette.
- Les flèches en haut du menu reviennent d'un écran et avancent de nouveau ; les écrans de détail indiquent la
  section à laquelle ils appartiennent.
- Une nouvelle tâche et un nouvel environnement sont des dialogues par-dessus leur liste ;
  « Annuler » ou Échap revient en arrière.
- Les ateliers n'ont pas de section à eux : la page d'un projet liste les siens, celle d'un environnement ceux
  qu'il porte. Une tâche crée son atelier. « Supprimer les ateliers fusionnés » supprime ceux dont la pull
  request est fusionnée et qui ne contiennent rien d'autre.
- Un écran sur un environnement qui ne répond pas, ou qui parle un autre contrat, le dit au-dessus de son
  contenu, avec ce qu'il faut faire.
- Ce qui vous attend a la couleur de ce qui vous est demandé, sur l'aperçu et dans les notifications : rouge
  pour un échec, jaune pour une autorisation à donner ou un point à surveiller, bleu pour une relecture ou une
  publication de code, rose pour des commandes à approuver. Un lecteur d'écran le dit aussi en mots.
- La cloche liste les dernières notifications non lues : ce qui vous attend encore, et ce qui est terminé
  (runs en échec, tâches finies, pull requests fusionnées, mises à jour). « Notifications » les liste toutes,
  et marque chacune comme lue ou non lue. La barre d'état résume chaque environnement et les tâches, et finit
  par la version du client.
- La palette range par catégories les actions, les écrans, les environnements, les projets, les ateliers, les tâches
  et la documentation ; taper le nom d'une catégorie montre tout ce qu'elle contient.
- Touches : `Ctrl K` ou `/` pour la palette, `g` puis une lettre pour une section, `t` pour une nouvelle tâche,
  `h` pour l'aide de l'écran, `?` pour la liste des touches, où toutes sauf `Ctrl K` peuvent être changées.
  `Ctrl` et la molette, `Ctrl +` et `Ctrl −` agrandissent ou réduisent l'affichage sur tous les écrans, `Ctrl 0` revient à 100 %.
  `Alt ←`, `Alt →` et `F5` reviennent en arrière, avancent et relisent les données. Les flèches se déplacent dans le « ⋯ » d'une ligne.
- En haut du menu se trouvent retour, avance et « Actualiser », puis « Chercher ou agir », qui ouvre la palette.
- « Orchestrateur » démarre et arrête celui de ce poste, qui tourne jusqu'à ce que l'application soit quittée. Il
  a les onglets « Tâches », « Projets » (déplacer un projet) et « Processus ». La page d'une
  tâche donne sa carte, sa pull request et l'atelier où essayer le travail.
- Une tâche relue a un bouton « Publier… ». Une fenêtre récapitule ce qui sera envoyé (dépôt, branche, commits,
  commit relu) et prévient quand le dépôt est public. La page suit ensuite la
  [publication](orchestrator.md#publication) étape par étape, et dit quoi faire quand elle s'arrête.
- Une nouvelle tâche rappelle les modèles de son niveau, lus dans le `routing.toml` de ce poste ; la
  matrice en choisit un, il n'y a pas de choix manuel. Une tâche de niveau 5 peut être validée dès sa
  création. Une tâche qui attend le niveau le plus haut peut être validée, ou passée au niveau du dessous.
  Sur un orchestrateur distant, valider demande la [clé opérateur](#approuver-des-commandes).
- « Aperçu » mène à une nouvelle tâche et montre l'orchestrateur de chaque projet.
  « Journal » filtre par environnement, projet, agent, type et gravité. Il montre les tentatives des agents,
  les passages des règles, et ce qui a changé dans les ateliers, les environnements et les projets. Ces
  derniers changements sont constatés par cette application quand elle lit les environnements : un changement
  fait pendant qu'elle était fermée porte la date de son ouverture. Une clé de déploiement trouvée révoquée
  par une vérification apparaît dans « À traiter ».
- « Règles » montre, pour un projet, ce qui déclenche chaque règle, ce qu'elle lance et où, avec un
  interrupteur par environnement et l'historique de ses passages. Les règles sont écrites dans le projet
  ([`.spillway/rules.toml`](spillway-project.md#règles)) ; seuls les interrupteurs changent ici. Le nom d'un
  agent mène à sa ligne sur la page du projet, qui liste ses agents et pourquoi chacun est actif.
- « Commandes à approuver » s'atteint depuis « À traiter », la page d'un atelier ou la palette : voir
  [plus bas](#approuver-des-commandes).
- « Configuration » a une page par rubrique. « Limites » fixe les ateliers et les runs qu'un environnement
  prend à la fois ; « Seuils d'alerte » peut donner à un environnement ses propres seuils. « Affichage »
  règle le zoom de toute la fenêtre, de 80 à 200 %, et sa couleur principale parmi sept ; les deux sont gardés
  au prochain démarrage. Un état que l'on confondrait avec la couleur choisie change la sienne ; le logo reste rose.
- Le nom d'une branche ouvre sa page sur GitHub, sur la page d'un atelier, sur celle d'une tâche et dans
  « Restes sans application ». Là où le nom ouvre l'atelier, « GitHub » est à côté. Une branche que GitHub
  n'a pas le dit, et celle d'une autre forge reste un texte.
- La page d'un atelier dit ce qu'est devenue la pull request de sa branche (brouillon, ouverte, fusionnée ou
  fermée), avec un lien vers elle, et la table des ateliers d'un projet aussi. Pour un travail fait à la main,
  « Créer une pull request… » en ouvre une après un récapitulatif : les commits, les fichiers qui ne partiront
  pas parce qu'aucun commit ne les contient, et un avertissement quand le dépôt est public ou que la
  branche modifie ses workflows GitHub, qui peuvent se lancer avec ses secrets dès l'envoi. Seul le commit du
  récapitulatif est envoyé, depuis ce poste et avec votre accès à GitHub ; personne ne l'a relu, et Spillway ne
  fusionne jamais. Quand votre app n'a pas le droit d'ouvrir des pull requests, « Créer sur GitHub » ouvre la
  page de GitHub. Une tâche publie elle-même son travail : rien n'est proposé ici avant qu'elle soit
  terminée ou en échec.
- Un atelier a les onglets « Informations » et « Journaux ». La page d'un environnement ou d'un projet vérifie
  une clé de déploiement à la demande ; la commande de rotation est affichée, pas lancée.
- « Documentation » contient le guide et le glossaire, en anglais et en français : ils font partie de
  l'application et se lisent sans réseau. Les autres pages s'ouvrent dans le navigateur, sur le site de
  documentation. « Aide » ouvre à côté de l'écran la page qui en parle, et Échap la ferme ; « Que faire ? »
  après une erreur ouvre la page qui l'explique.
- « Versions » montre aussi la licence des polices incluses (IBM Plex et Rubik, SIL OFL 1.1), que
  l'exécutable embarque.
- Le premier lancement est un assistant en trois étapes sur toute la fenêtre (environnement, GitHub, projet).
  Il s'ouvre tant que rien n'est en place, jusqu'à « Terminer ». Chaque étape peut être passée et reprise.
  Fermée avant la fin, l'application se rouvre à l'étape où vous vous êtes arrêté, tant qu'il n'y a aucun projet.

## Fraîcheur des données

La fenêtre relit tout chaque minute tant qu'elle est visible, et aussitôt quand vous y revenez après
plus de 30 secondes. Les ateliers, l'orchestrateur et les tâches du poste, qui ne demandent aucune connexion,
sont relus toutes les 5 secondes, et à chaque retour dans la fenêtre : ce qui y a changé apparaît sans attendre
la minute. Ce qui est affiché reste jusqu'à la réponse. L'heure de la dernière lecture complète est en haut, et
le menu a un bouton « Actualiser » pour relire tout de suite. Ce bouton relit aussi les réglages et les
fournisseurs de modèles, qui sont relus chaque minute tant que « Configuration » est ouverte.

## Alertes, icône et arrière-plan

« Configuration > Notifications et zone de notification » choisit ce dont le système est averti, et permet de
l'essayer. L'application lit pour cela les environnements toutes les 2 minutes, fenêtre fermée ou non.

- Elle demande aussi à GitHub toutes les 10 minutes ce que deviennent les pull requests ouvertes des tâches,
  quels que soient vos choix ici. Fusionnée, la tâche se termine ; fermée sans fusion, elle vous attend dans
  **À traiter**. Elle ne fusionne jamais, et une réponse qui n'arrive pas ne change rien.
- Une alerte dit ce qui s'est passé et nomme l'environnement ou le projet, jamais un titre, une branche, une
  commande ou un message : elle peut s'afficher sur un écran verrouillé. Le détail est dans la fenêtre.
- Quand une commande attend votre accord, l'alerte ne nomme que l'environnement. Elle vient une fois pour la
  même commande, et de nouveau quand son contenu change. « Une commande attend votre accord » la désactive ;
  la commande reste dans **À traiter**.
- L'icône de la zone de notification montre combien de tâches sont en cours et ce qui vous attend. Son menu
  ouvre la fenêtre, met les alertes en pause jusqu'à la fin de l'application, et quitte.
- Fermer la fenêtre laisse l'application en arrière-plan tant que l'icône est affichée. Sans l'icône, fermer
  quitte. **GNOME n'affiche pas d'icône sans une extension** (comme AppIndicator) ; sous Linux, l'icône demande
  aussi `libayatana-appindicator3`.
- Quitter pendant qu'une tâche est en cours pose d'abord la question, même si son agent n'a pas encore démarré :
  la laisser finir (l'application reste ouverte), ou l'arrêter et quitter. De même depuis le menu de l'icône. Une
  tâche qui vous attend (accord, décision, publication) ne demande rien. Si un agent ne peut pas être arrêté, la
  fenêtre dit pourquoi et vous laisse quand même quitter. Rien n'est demandé quand la session de l'ordinateur se ferme.
- Relancer l'application ramène la fenêtre de celle qui tourne.
- Sous Windows, l'application écrit son nom d'affichage dans le registre du compte courant, sans quoi le
  système ignore ses alertes. Il n'y a pas de désinstalleur : après avoir supprimé l'application, retirez la clé
  dans PowerShell :

  ```powershell
  Remove-Item "HKCU:\Software\Classes\AppUserModelId\dev.spillway.desktop"
  ```

## Mettre en place depuis la fenêtre

L'application ajoute un environnement, lie et délie GitHub, et crée ou déploie un projet, comme le fait la
ligne de commande ([spec](../../specs/spec-ui-data.md#setting-up-environment-github-link-project)).

- **Ajouter un environnement** prend l'adresse et les rôles de la machine, essaie la connexion, montre où mène
  vraiment l'adresse et l'empreinte de la clé d'hôte, puis ajoute la machine une fois que vous avez confirmé.
  Les rôles remplacent ceux de la machine : si cela en retirait, ou s'ils ne peuvent pas être lus, la fenêtre
  le dit et attend que vous choisissiez entre les remplacer et les garder.
- La page d'un environnement change ses rôles (**Modifier les rôles**), son runner (**Modifier le runner**) et
  son identité Git (**Configurer**). Les adresses e-mail sont envoyées à l'environnement et ne sont plus jamais
  affichées.
- **Votre GitHub App**, au premier lancement, sur la page de liaison et dans **Configuration > GitHub**, se met
  en place en [quatre étapes guidées](guide/github.md) : créer
  [votre app](projects.md#votre-github-app-une-fois), donner son client id, lier votre compte, installer l'app.
  Chaque étape est vérifiée, et la configuration peut être quittée puis reprise.
- **Configuration > GitHub** montre le compte lié et permet de le délier. Cela n'efface que les jetons de ce
  poste ; la page dit comment révoquer l'accès sur GitHub.
- **Créer un projet** et **Lier un dépôt existant** demandent quoi et où, puis vérifient tout ce dont le
  déploiement a besoin avant de créer quoi que ce soit : les programmes de ce poste, la release à épingler, votre
  accès Git à GitHub, les permissions de votre app et la place sur l'environnement. Ce qui manque est accompagné
  de ce qui le répare. La liste des dépôts contient ceux auxquels la GitHub App a accès, et dit si chacun a
  `.spillway/`. La page d'un projet sur GitHub y mène aussi.
- **La clé SSH de ce poste**, que Git montre à GitHub, est créée par ces vérifications quand il n'y en a pas
  (`~/.ssh/id_ed25519`), puis la fenêtre vous guide pour l'ajouter à votre compte GitHub. Un fichier existant
  n'est jamais remplacé. S'il ne reste que la clé privée, sa partie publique est réécrite à côté.
  - La phrase secrète est à votre choix. **Sans elle, tout programme lancé sous votre compte, agents compris, peut
    pousser sur vos dépôts avec la clé.**
  - Avec elle, la phrase est demandée une fois à chaque ouverture de l'application, au premier accès à GitHub.
    Elle reste dans la mémoire de l'application. La clé peut aussi être dans `ssh-agent` : rien n'est alors
    demandé. Les connexions aux environnements n'utilisent pas cette phrase : pour elles, chargez la clé dans
    `ssh-agent`.
  - Dans l'application, `ssh` s'adresse à l'application, et non plus à une autre fenêtre de votre système. Sous
    Windows, il faut l'OpenSSH du système, 8.4 ou plus récent ; sous macOS, chargez la clé dans `ssh-agent`.
- Un nouveau projet est ensuite [décrit](guide/start.md#décrire-le-projet) : votre idée, la réponse d'un modèle
  que vous interrogez vous-même, les points qui vous reviennent, les agents qui en découlent. Le dépôt est
  créé à la fin. Ce que vous saisissez reste jusque-là sur ce poste, dans `briefs.json` du dossier d'état du
  client ; un texte qui semble contenir un secret n'est pas gardé. La définition d'un projet existant s'écrit
  ou se complète de la même façon, par une pull request.
- Un déploiement montre l'état de chaque étape. La clé de déploiement est la seule faite à la main :
  l'application la copie, ouvre la page de GitHub et voit quand elle est ajoutée. Une étape en échec se relance seule. Un déploiement interrompu
  est listé pour être repris ou abandonné ; l'abandonner le retire seulement de la liste, et ne défait rien sur
  GitHub ni sur l'environnement. Restez sur la page pendant qu'il tourne : la quitter laisse finir l'étape en
  cours et n'en commence pas d'autre.
- La page d'un projet lit son dépôt sur GitHub à l'ouverture, et à la demande. **Règles GitHub** compare chaque
  ruleset à celle que le projet attend
  ([`[[github.rules]]`](../../specs/spec-project-definition.md#expected-github-settings-github)) : en rouge
  quand elle manque ou est désactivée, en orange quand elle diffère. Parmi les contrôles, Spillway n'exige que
  les deux revues (pull request et sécurité), que la CI du projet lance et publie sous les noms donnés par le
  projet (`[github.reviews]`) ; les autres sont montrés sans être comparés. Spillway ne voit jamais qui peut
  contourner une ruleset. **Terminer les réglages** parcourt ce qui reste, une étape à la fois : l'accès de
  l'app, la clé de déploiement, les rulesets et la branche par défaut. Spillway écrit les fichiers à importer et
  ouvre la bonne page ; il ne change jamais ces réglages lui-même.
- **Revues exigées**, sur la page d'un projet, nomme les deux jobs de la CI qui relisent ses pull requests et sa
  sécurité, et dit quand la CI n'a pas un tel job. **Choisir** liste les jobs lus dans `.github/workflows`, sur la
  branche par défaut ; ceux qui ne peuvent pas être exigés sont listés avec la raison (un nom connu seulement
  quand le job tourne, un workflow qui n'est pas lancé sur toutes les pull requests, un nom utilisé deux fois). Le
  choix ouvre une pull request sur `.spillway/project.toml`, avec l'accès Git de ce poste, et s'applique une fois
  fusionnée. La ruleset sur GitHub exige encore les anciens noms à ce moment : mettez-la à jour aussi. Spillway ne
  juge ni les filtres `branches` ni le `if` d'un job, et ne liste pas une CI autre que GitHub Actions : écrivez
  alors ses deux contrôles dans `[github.reviews]` à la main.
- **Changer**, à côté du groupe d'un projet, déplace son clone sur tous les environnements, ou sur aucun. C'est
  refusé tant que le projet a des ateliers ou qu'un orchestrateur le gère, et les commandes déjà approuvées sont
  à approuver de nouveau.
- **Changer**, à côté du mode des agents, demande un autre mode par une pull request : la branche par défaut
  n'est jamais écrite, et aucun autre choix n'est proposé tant qu'une demande attend sa revue
  ([mode des agents](projects.md#mode-des-agents)).

Elle lance `ssh` et `ssh-keygen` pour un environnement, `curl` et le trousseau du système pour GitHub, `git` et
`spillway-project` pour adopter Spillway. Les programmes du système doivent être dans le `PATH` de l'application.
Ceux de Spillway sont cherchés à côté de l'application, puis dans son propre dossier
(`~/.local/share/spillway/bin`, `%LOCALAPPDATA%\spillway\bin` sous Windows), dans `~/.local/bin`, et dans le
`PATH`. Un programme qu'un autre compte aurait pu écrire n'est pas lancé, et `spillway-project` doit être à la
version de l'application : quand il manque, l'application propose de l'installer dans son propre dossier, depuis
la release de sa version, après contrôle des sommes.

Ce qui échoue est gardé dans `errors.log`, à côté de la base de l'interface : la commande, son code et son
message, jamais ses arguments.

## Approuver des commandes

Une commande d'un projet n'est lancée qu'une fois [approuvée](spillway-env.md#approbation-des-commandes-du-projet),
avec le contenu des fichiers qu'elle couvre. « Commandes à approuver » liste ce qui attend sur chaque
environnement qui répond : la commande, ses fichiers, et ce qui a changé depuis votre dernière approbation
depuis ce poste, ou le contenu entier. Relisez, puis approuvez une commande ou toutes. Si quelque chose a
changé entre-temps, rien n'est approuvé.

Sur un environnement distant, cela utilise la clé de votre
[compte opérateur](../../scripts/vps-dev-setup/README.md#operator-account) :

- la clé est `~/.ssh/spillway_operator`, le compte `spillway-operator`, à l'adresse que l'environnement a déjà.
  Une autre clé ou un autre compte se règle dans `ui.toml`, à côté d'`environments.toml` :

  ```toml
  [approvals]
  user = "my-operator"
  key = "/home/me/.ssh/my_operator_key"
  ```

- sa phrase secrète est demandée une fois par lot, puis oubliée. Elle n'est jamais écrite, ni journalisée, ni
  donnée à un autre programme que `ssh` ;
- activer une [règle](orchestrator.md) d'un orchestrateur distant la demande aussi. En désactiver une ne la
  demande jamais ;
- valider le [niveau le plus haut](orchestrator.md#approuver-le-niveau-le-plus-haut) d'une tâche d'un
  orchestrateur distant la demande de même. La fenêtre nomme le dépôt : l'accord vaut pour cette tâche dans ce
  dépôt, et l'orchestrateur le prend en compte en moins d'une minute.

**Donnez une phrase secrète à cette clé, et ne la mettez jamais sur un environnement.** Sous Windows,
l'application ne peut demander la phrase secrète qu'avec l'OpenSSH du système, 8.4 ou plus récent (`ssh -V`
répond `OpenSSH_for_Windows`) : s'il est plus ancien, mettez-le à jour, ou utilisez `ssh-agent`. Sous macOS,
utilisez `ssh-agent`.

**Configuration > Approbations** permet d'utiliser `ssh-agent` à la place, désactivé par défaut. Tant que la clé
est chargée, tout programme de votre compte peut l'utiliser, y compris un agent qui y tourne. Chargez-la avec
`ssh-add -c` (chaque usage est confirmé) ou `ssh-add -t 15m` (oubliée après 15 minutes), et faites tourner les
agents de ce poste sous un autre compte.

Sur le poste, qui n'a qu'un compte, aucune clé n'est demandée : une approbation y est un rappel de relire, pas
une protection contre un agent du même compte. L'écran le dit dès qu'une commande du poste attend.

## Depuis une release

| Système | Fichier |
| --- | --- |
| Linux x86_64 | `spillway-desktop` |
| Linux ARM64 | `spillway-desktop-aarch64-unknown-linux-gnu` |
| Windows x86_64 | `spillway-desktop-x86_64-pc-windows-msvc.exe` |
| Windows ARM64 | `spillway-desktop-aarch64-pc-windows-msvc.exe` |

C'est un seul exécutable, sans installeur. Rien ne le met à jour : téléchargez le fichier de la release suivante. Il
lui faut les programmes cités ci-dessus et la webview du système :

- Windows : le runtime WebView2, inclus dans Windows 11 et dans Windows 10 à jour.
- Linux : WebKitGTK 4.1, dans le paquet `webkit2gtk4.1` sous Fedora et `libwebkit2gtk-4.1-0` sous Debian ou Ubuntu.

Les licences des logiciels qu'elle contient sont dans `THIRD-PARTY-LICENSES.txt`, dans la même release.

Comparez le fichier à `checksums.txt`, que couvre sa [signature minisign](releases.md), avec
[minisign](https://jedisct1.github.io/minisign/) 2 ou plus récent et les trois fichiers dans un même dossier. Sous
Linux, avec le nom de votre fichier :

```bash
minisign -V -p spillway-release.pub -m checksums.txt -x checksums.txt.minisig
grep ' spillway-desktop$' checksums.txt | sha256sum --check --strict && chmod +x spillway-desktop
```

Sous Windows, dans PowerShell. Le fichier n'a pas de signature Windows (Authenticode) : Windows peut donc avertir avant
de le lancer :

```powershell
minisign -V -p spillway-release.pub -m checksums.txt -x checksums.txt.minisig
Get-FileHash .\spillway-desktop-x86_64-pc-windows-msvc.exe -Algorithm SHA256
```

`spillway-release.pub` est la clé publique, donnée par l'opérateur. Le commentaire de confiance qu'affiche
minisign doit nommer la version de la release, et l'empreinte doit être celle de la ligne du fichier dans
`checksums.txt` (majuscules et minuscules confondues).

## Compiler sous Windows

Il faut, une fois :

- Rust 1.92 ou plus récent, par [rustup](https://rustup.rs), avec la chaîne d'outils MSVC ;
- les Visual Studio Build Tools, charge de travail « Desktop development with C++ » ;
- le runtime WebView2 (inclus dans Windows 11 et dans Windows 10 à jour) ;
- Node.js 24 avec npm ;
- le client OpenSSH (la fonctionnalité facultative de Windows), pour joindre les environnements. S'il
  manque, ou si un terminal comme Git Bash a lancé un `ssh-agent` (`SSH_AUTH_SOCK` est défini), Spillway
  prend le premier `ssh` du `PATH`.

Puis, dans PowerShell, depuis le dépôt :

```powershell
cd crates\spillway\ui
npm ci
npm run build
cd ..\src-tauri
cargo build --release --locked
.\target\release\spillway-desktop.exe
```

`npm ci` installe les versions exactes du fichier de verrou et ne lance aucun script d'installation (`.npmrc`).
La vue est embarquée à la compilation : après l'avoir modifiée, refaites les deux compilations.

L'application lit `%APPDATA%\spillway\` (`environments.toml`, `github.toml`, `ui.toml`) et garde sa base de
données dans `%LOCALAPPDATA%\spillway\client\ui.sqlite`. Les environnements s'ajoutent dans l'application ou
avec `spillway env add` ([environnements](environments.md)) ; compilez le client avec
`cargo build --release --locked -p spillway` à la racine.

Lier GitHub garde les jetons dans le Gestionnaire d'identification de Windows, comme identifiant générique
nommé `spillway:github` de l'utilisateur connecté, gardé sur ce poste (il n'est pas itinérant). Il faut `curl`
(inclus dans Windows). Une ouverture de session sans jeu d'identifiants, comme certaines sessions SSH, est
refusée. L'état du client (le verrou GitHub, les déploiements) est dans `%LOCALAPPDATA%\spillway\client`. L'application
a été lancée et parcourue sous Windows, sans GitHub, ni clé, ni environnement joignable : cela reste à y essayer.

## Compiler sous Linux

Sous Debian ou Ubuntu, installez les bibliothèques de la webview (en administrateur) :

```sh
sudo apt-get install build-essential libwebkit2gtk-4.1-dev libxdo-dev libssl-dev \
  libayatana-appindicator3-dev librsvg2-dev libdbus-1-dev
```

Puis les mêmes étapes, avec `/` dans les chemins.

## Sur une machine sans ces bibliothèques

`cargo check` et `cargo clippy` ne lient rien : la coque peut quand même être vérifiée avec un dossier de
fichiers `.pc` vides (`Name`, `Description` et une `Version` élevée, rien d'autre), un par bibliothèque que
demandent les scripts de compilation (ils la nomment en échouant), donné dans `PKG_CONFIG_PATH`. Rien ne peut
être lié ni lancé de cette façon, tests compris.

## Dépendances

`tauri` et `tauri-build` sont épinglés à une version exacte. Sous Linux, les alertes, et un second lancement
qui montre la fenêtre du premier, passent par la crate `dbus` que `tauri` utilise déjà ;
`tauri-winrt-notification`, `winreg` et `windows-sys` ne servent que sous Windows. La CI lance `cargo deny` sur les deux fichiers de
verrou avec `.github/deny.toml`.

Le `Cargo.lock` de la coque verrouille aussi les dépendances des crates du workspace qu'elle utilise : un
changement du `Cargo.lock` racine peut donc le rendre périmé. La CI le vérifie en premier. Pour le rafraîchir en
n'ajoutant que ce qui manque, puis le vérifier (depuis la racine) :

```sh
cargo metadata --format-version 1 --manifest-path crates/spillway/src-tauri/Cargo.toml > /dev/null
cargo metadata --locked --format-version 1 --manifest-path crates/spillway/src-tauri/Cargo.toml > /dev/null
```
<!-- translates: 15cda9bf6e0ef4187896a4f6a66cbf9b53c01216 -->
